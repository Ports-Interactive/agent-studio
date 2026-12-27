//! A reply as something to read (docs/REVAMP.md, Chat): who answers, its work on a line that hangs from
//! the model's print, under headings from its plan, and its answer. While it runs, what is done and out
//! of sight folds to a line; once it ended all of its work folds under `Work history`, and its answer
//! stays with a card for all it made. Summed up instead of read, its calls stand together in lines, and
//! a card at the end says what it does now.
mod after;
mod agent;
mod came;
mod cards;
mod code;
mod entry;
mod fold;
mod found;
mod glance;
mod inside;
pub mod items;
mod live;
mod people;
mod saw;
mod started;
mod step;
mod stops;
mod stretch;
pub mod tree;

pub use agent::agent_work;
pub use code::path;
pub use fold::{Reads, fold_above, fold_done};
pub use people::{addressed, begins_with, mine, others, told_from, writer};

use super::{
    Of, Piece, answer,
    days::{Day, clock},
    parts::{Part, divided},
    switches::switch_at,
};
use crate::{
    client::Host,
    composer, format,
    kit::{El, el, icon, print, soft, time},
    look::{
        HasLook,
        arranged::{Folds, Marks, Work as Shows},
    },
    model::{Chat, HasModel, Message, limits, names},
    ui::{ModelMark, made_of},
    work::{self, lane::Lane},
};
use cards::Cards;
use entry::card;
use gpui_kit::{App, Entity, SharedString, Window};
use items::Sort;
use std::rc::Rc;
use tree::{Around, Leaf, Node, around, leaf};

/// The element the messages of a chat stand in, with nothing in it yet.
pub fn column() -> Around {
    around(|| el("div.col").attr("data-part", "messages"))
}

/// Whether the end of `chat`, which is about to show, still waits for what its last calls printed: that
/// takes another room than is kept for it, and what stands above would move as it comes. Asks for it.
pub fn awaits(chat: &Entity<Chat>, cx: &mut App) -> bool {
    /// More of them than a view of the chat holds.
    const LAST: usize = 16;
    let of = {
        let own = chat.read(cx);
        let Some(last) = own.messages.last().filter(|message| message.is_reply()) else {
            return false;
        };
        Of {
            chat: chat.clone(),
            chat_id: own.id.clone(),
            message: last.id.clone(),
            last: true,
            read_only: false,
        }
    };
    // The work of one that ended is folded, unless its reader has it otherwise.
    if !stops::is_open(&of, cx) && cx.own().chat.folds != Folds::Never {
        return false;
    }
    let Some((work, divided)) = work::worked_out(&of, cx).zip(divided(&of, cx)) else {
        return false;
    };
    let Some(part) = divided.parts.last() else {
        return false;
    };
    let lane = Lane::reading(&of, &work, part.key.clone(), true);
    // Another computer takes its time.
    let connection = lane.connection(cx);
    if cx.model().workspace.read(cx).host_of(connection.as_deref()) != Host::Here {
        return false;
    }
    let calls: Vec<usize> = {
        let work = work.borrow();
        work.timeline
            .calls
            .iter()
            .rev()
            .take(LAST)
            .copied()
            .collect()
    };
    let mut waits = false;
    for at in calls {
        let tool = lane
            .message(cx)
            .and_then(|message| Some(lane.call(message, at)?.into_owned()));
        let Some(tool) = tool.filter(|tool| Sort::of(tool).prints()) else {
            continue;
        };
        let read = came::returned(&lane, &tool, cx);
        waits |= read.is_some_and(|read| read.shown.is_none() && read.failed.is_none());
    }
    waits
}

/// The reply `of` in its elements, or none where it is none.
pub fn reply(of: &Of, at: usize, cx: &mut App) -> Option<Around> {
    let own = cx.own();
    let work = work::worked_out(of, cx)?;
    let divided = divided(of, cx)?;
    let message = of.read(cx)?;
    let open = stops::is_open(of, cx);
    let tiled = own.chat.marks == Marks::Tile;
    let reads = own.chat.work == Shows::Read;
    let id = of.message.clone();
    let tile = tiled.then(|| mark_of(of, message, cx));
    let named = tile.clone();
    let mut article = around(move || {
        let own = el("article.reply").attr("data-reply", &id);
        match &named {
            Some(_) => own.class("tiled").child(el("span.tile")),
            None => own,
        }
    });
    if let Some((mark, version)) = tile {
        let id = of.message.clone();
        article = article.begins_as(move || {
            let tile = el("span.tile")
                .style("height:0")
                .child(print(&mark, 28., None))
                .children((!version.is_empty()).then(|| el("small").child(version.clone())));
            el("article.reply.tiled")
                .attr("data-reply", &id)
                .child(tile)
        });
    }
    let mut story = around(move || if reads { el("div.story") } else { el("div") });
    let mut shown = answer::Shown::beside(&divided.places);
    let works = divided.parts.iter().any(|part| part.works) && own.chat.work != Shows::Line;
    let mut cards = Cards::of(of, open, works, cx);
    story.extend(switched(of, at, cx));
    story.extend(who(of, cx));
    story.extend(mismatch(of, cx));
    let count = divided.parts.len();
    for (index, part) in divided.parts.iter().enumerate() {
        let last = index + 1 == count;
        if part.steer.is_some() {
            story.extend(people::steered(of, part, cx));
        }
        let lane = Lane::reading(of, &work, part.key.clone(), open && last);
        if open && last {
            let cards = std::mem::take(&mut cards);
            trail(
                of,
                part,
                &lane,
                &divided.answer,
                &mut shown,
                cards,
                &mut story,
                cx,
            );
        } else {
            past(part, &lane, &mut cards, &mut story, cx);
            let mut outs = around(|| el("div.outs"));
            if let Some(told) = &part.told {
                let key = format!("told/{}", told.id);
                let said = answer::told(of, &key, told, last, &mut shown, cx);
                outs.extend(prose(said, true));
            }
            if last {
                let cards = std::mem::take(&mut cards);
                outs = ended(of, &divided.answer, &mut shown, cards, outs, cx);
            }
            story.push(outs);
        }
    }
    if !open {
        story.extend(after::after(of, cx));
        story.extend(after::knew(of, cx));
    }
    Some(article.child(story))
}

/// The print of the model that answered, and its version.
fn mark_of(of: &Of, message: &Message, cx: &App) -> (ModelMark, SharedString) {
    let name = names::reply_model_name(message);
    let provider = message
        .settings
        .as_ref()
        .map_or(of.chat.read(cx).settings.provider, |own| own.provider);
    let mark = ModelMark::of(provider, &name);
    let version = mark.version.clone().unwrap_or_default();
    (mark, version)
}

/// Who answers, and since when.
fn who(of: &Of, cx: &App) -> Option<Leaf> {
    let marks = cx.own().chat.marks;
    if marks == Marks::None {
        return None;
    }
    let message = of.read(cx)?;
    let name = names::reply_model_name(message);
    let at = clock(&message.created_at);
    let (mark, _) = mark_of(of, message, cx);
    let version = made_of((&name, &at, marks));
    let says = at
        .as_ref()
        .map_or(name.to_string(), |at| format!("{name}, {at}"));
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        own.role("heading")
            .says(says.clone())
            .children((marks == Marks::Print).then(|| print(&mark, 16., None)))
            .child(el("b").child(name.clone()))
            .children(at.clone().map(|at| el("time").child(at)))
    };
    Some(leaf(of.key("who"), version, || el("div.who"), draw).told_whole())
}

/// What the reply ran otherwise than the one before.
fn switched(of: &Of, at: usize, cx: &App) -> Option<Leaf> {
    let settings = cx.model().workspace.read(cx).settings();
    let switch = switch_at(&of.chat.read(cx).messages, at, &settings.fleet)?;
    let words = SharedString::from(format!("Switched to {}", switch.words));
    let version = made_of(&words);
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        own.child(icon("arrow-right-left", 14.))
            .child(words.clone())
    };
    Some(leaf(of.key("switch"), version, || el("p.aside"), draw).told_whole())
}

/// That another model answered than the one that was picked.
fn mismatch(of: &Of, cx: &App) -> Option<Leaf> {
    let mismatch = names::mismatch(of.read(cx)?)?;
    let words = SharedString::from(format!(
        "Ran {} instead of {}",
        mismatch.ran, mismatch.picked
    ));
    let version = made_of((&words, &mismatch.reason));
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        let own = own.child(icon("circle-alert", 14.)).child(words.clone());
        match &mismatch.reason {
            Some(reason) => own.title(*reason),
            None => own,
        }
    };
    Some(leaf(of.key("mismatch"), version, || el("p.aside.is-warn"), draw).told_whole())
}

/// The words of an answer as entries, with what stands among them.
fn prose(pieces: Vec<Piece>, free: bool) -> Vec<Node> {
    let section = move || match free {
        true => el("section.en.says-en.free").child(el("span")),
        false => el("section.en.says-en").child(el("span")),
    };
    // Below the work each has an element around it, by which it is one of several.
    let within = |own: Node| match free {
        true => around(|| el("div")).child(own).into(),
        false => own,
    };
    let mut all: Vec<Node> = Vec::new();
    let mut words: Vec<Leaf> = Vec::new();
    let gather = |words: &mut Vec<Leaf>, all: &mut Vec<Node>| {
        if !words.is_empty() {
            let said = around(|| el("div.prose")).children(std::mem::take(words));
            all.push(within(around(section).child(said).into()));
        }
    };
    for piece in pieces {
        if piece.words {
            words.push(Leaf::holding(
                piece,
                || el("div"),
                |own, held| own.put(held),
            ));
        } else {
            gather(&mut words, &mut all);
            all.push(within(card(piece, free).into()));
        }
    }
    gather(&mut words, &mut all);
    all
}

/// The work of the part of the reply that runs, with its answer as that comes, and what it does now.
#[allow(
    clippy::too_many_arguments,
    reason = "each says one thing of the reply"
)]
fn trail(
    of: &Of,
    part: &Part,
    lane: &Rc<Lane>,
    answer: &SharedString,
    shown: &mut answer::Shown,
    mut cards: Cards,
    story: &mut Around,
    cx: &mut App,
) {
    let own = cx.own();
    let reads = own.chat.work == Shows::Read;
    let stretches = stretch::stretches(lane, part, cx);
    let (stretches, waits) = fold::paced(of, stretches, cx);
    // What is still being written shows up to where its last sentence ends, so that no half of one is
    // read.
    let runs = of.read(cx).is_some_and(|message| message.is_running());
    let answer = match runs {
        true if waits => SharedString::default(),
        true => whole_words(answer),
        // It says no more.
        false => answer.clone(),
    };
    let said = answer::pieces(of, &answer, shown, cx);
    let answers = !said.is_empty();
    let head = live::head(of, lane, &stretches, answers, cx);
    let mut own_trail = match reads {
        true => around(|| el("div.trail")),
        false => around(|| el("div.by-steps")),
    };
    for stretch in stretches {
        own_trail.extend(stretch::entries(lane, stretch, &mut cards, cx));
    }
    own_trail.extend(prose(said, false));
    own_trail.extend(cards.rest());
    let stopped = stops::stopped(of, cx);
    own_trail.extend(stopped.map(|own| entry::placed(own, false)));
    own_trail.extend(head);
    story.push(own_trail);
}

/// `text` up to where its last sentence or line ends.
fn whole_words(text: &SharedString) -> SharedString {
    let ends = [". ", "? ", "! ", ": ", "\n"];
    let end = ends.iter().filter_map(|end| text.rfind(end)).max();
    match end {
        Some(end) if end + 1 < text.len() => text[..=end].to_owned().into(),
        Some(_) => text.clone(),
        None => SharedString::default(),
    }
}

/// The work of a part that is over, folded under its heading.
fn past(part: &Part, lane: &Rc<Lane>, cards: &mut Cards, story: &mut Around, cx: &mut App) {
    let own = cx.own();
    if !part.works || own.chat.work == Shows::Line {
        return;
    }
    let name = SharedString::from("history");
    let never = own.chat.folds == Folds::Never;
    let open = lane.left(&name, cx).unwrap_or(never);
    let mut past = around(|| el("div.past"));
    let (flips, version) = (lane.clone(), made_of(open));
    past.push(
        leaf(
            lane.key("history"),
            version,
            || el("button.past-head"),
            move |own, _, cx| {
                let (lane, name) = (flips.clone(), name.clone());
                let turn = icon("chevron-right", 14.)
                    .class("turn")
                    .class_if(open, "down");
                own.key(lane.key("history"))
                    .focused_by(&lane.focus(cx))
                    .expanded(open)
                    .child(el("span.sg").child(turn))
                    .child("Work history")
                    .press(move |_, _, cx| lane.set_open(&name, !open, cx))
            },
        )
        .told_whole(),
    );
    if open {
        let mut trail = match own.chat.work == Shows::Read {
            true => around(|| el("div.trail")),
            false => around(|| el("div.past-in")),
        };
        for stretch in stretch::stretches(lane, part, cx) {
            trail.extend(stretch::entries(lane, stretch, cards, cx));
        }
        past.push(trail);
        let closes = lane.clone();
        past.push(
            leaf(
                lane.key("collapse"),
                0,
                || el("button.past-end"),
                move |own, _, _| {
                    let lane = closes.clone();
                    own.key(lane.key("collapse"))
                        .child(el("span.sg").child(icon("chevron-up", 14.)))
                        .child("Collapse")
                        .child(el("i"))
                        // The heading takes the keyboard from what is gone.
                        .press(move |_, window, cx| {
                            lane.set_open(&"history".into(), false, cx);
                            lane.focus(cx).focus(window, cx);
                        })
                },
            )
            .told_whole(),
        );
    }
    story.push(past);
}

/// What stays in sight of a reply that ended: its answer with what stands in it, then a card for each
/// thing it made, asked or was stopped by.
fn ended(
    of: &Of,
    answer: &SharedString,
    shown: &mut answer::Shown,
    cards: Cards,
    mut outs: Around,
    cx: &mut App,
) -> Around {
    let said = answer::pieces(of, answer, shown, cx);
    outs.extend(prose(said, true));
    let within = |own: Node| around(|| el("div")).child(own);
    let stopped = stops::stopped(of, cx);
    outs.extend(stopped.map(|own| within(entry::placed(own, true).into())));
    outs.extend(cards.rest().into_iter().map(within));
    outs
}

/// The day a chat goes on, above that day's first message.
pub fn day(of: &Of, day: Day) -> Leaf {
    let version = made_of((&day.name, &day.date));
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        own.title(day.date.clone())
            .child(el("span").child(day.name.clone()))
    };
    leaf(of.key("day"), version, || el("div.day"), draw).told_whole()
}

/// The one line of a `/compact` reply, its user's or the app's own while the chat was idle: how it went,
/// and what it compacted and left.
pub fn compact(of: &Of, cx: &mut App) -> Option<Leaf> {
    let message = of.read(cx)?;
    let version = made_of((
        message.changes,
        of.last,
        of.chat.read(cx).running().is_some(),
    ));
    let own = of.clone();
    let draw = move |line: El, _: &mut Window, cx: &mut App| {
        let Some((row, runs, began)) = own.read(cx).map(|message| {
            let row = work::compaction::row(message, limits::limit_of(message));
            (
                row,
                message.is_running(),
                format::parse(&message.created_at),
            )
        }) else {
            return line;
        };
        let works = runs && !row.done;
        let detail = row.detail.as_ref().map(|detail| format!(", {detail}"));
        let words = format!("{}{}", row.label, detail.unwrap_or_default());
        let passed = began.filter(|_| works).map(|began| {
            let passed = (cx.clock() - began).max(0) as f64 / 1000.;
            el("time").child(time(passed))
        });
        let retries = row.failed && after::retries(&own, cx);
        let retry = retries.then(|| {
            let chat = own.chat_id.clone();
            soft("Retry")
                .key(own.key("retry"))
                .disabled(!composer::can_send(&chat, cx))
                .press(move |_, _, cx| composer::retry(&chat, cx))
        });
        line.class_if(row.failed, "is-bad")
            .child(match works {
                true => el("i.light.work"),
                false => icon("fold-vertical", 14.),
            })
            .child(words)
            .children(passed)
            .children(retry)
    };
    Some(leaf(of.key("compaction"), version, || el("p.aside"), draw))
}

/// The entries of the reply `of` on the line that hangs from its print, each by its key among the pieces
/// of its chat, with when it began, in milliseconds.
pub fn entries(of: &Of, cx: &mut App) -> Vec<(SharedString, u64)> {
    let Some((work, divided)) = work::worked_out(of, cx).zip(divided(of, cx)) else {
        return Vec::new();
    };
    let (running, count) = (stops::is_open(of, cx), divided.parts.len());
    let never = cx.own().chat.folds == Folds::Never;
    let (mut found, mut at) = (Vec::new(), 0);
    for (index, part) in divided.parts.iter().enumerate() {
        let live = running && index + 1 == count;
        let lane = Lane::reading(of, &work, part.key.clone(), live);
        // What is over is folded unless its reader has it open.
        if !live && !lane.left("history", cx).unwrap_or(never) {
            continue;
        }
        for stretch in stretch::stretches(&lane, part, cx) {
            if let Some(head) = &stretch.head {
                at = head.from;
                found.push((lane.key(&stretch.key), at));
            }
            for item in &stretch.items {
                at = item.from.unwrap_or(at);
                found.push((lane.key(&item.key), at));
            }
        }
    }
    found
}

/// The entry of the reply `of` that began last before `at`, in milliseconds into it: what folds it opens.
pub fn moment(of: &Of, at: u64, cx: &mut App) -> Option<SharedString> {
    let work = work::worked_out(of, cx)?;
    let divided = divided(of, cx)?;
    let running = stops::is_open(of, cx);
    let count = divided.parts.len();
    let mut found: Option<(Rc<Lane>, SharedString, SharedString)> = None;
    for (index, part) in divided.parts.iter().enumerate() {
        let live = running && index + 1 == count;
        let lane = Lane::reading(of, &work, part.key.clone(), live);
        for stretch in stretch::stretches(&lane, part, cx) {
            let head = stretch.head.as_ref().filter(|head| head.from <= at);
            if head.is_some() {
                found = Some((lane.clone(), stretch.key.clone(), stretch.key.clone()));
            }
            for item in stretch
                .items
                .iter()
                .filter(|item| item.from.is_none_or(|own| own <= at))
            {
                found = Some((lane.clone(), stretch.key.clone(), item.key.clone()));
            }
        }
    }
    let (lane, stretch, key) = found?;
    if !lane.live {
        lane.set_open(&"history".into(), true, cx);
    }
    fold::set(&lane, &fold::name(&stretch), true, cx);
    Some(lane.key(key))
}

/// How long a reply has run, or took, in seconds.
pub fn took(message: &Message, now: format::Millis) -> f64 {
    match message.is_running() {
        true => {
            let began = format::parse(&message.created_at);
            began.map_or(0., |began| (now - began).max(0) as f64 / 1000.)
        }
        false => message.duration_ms.unwrap_or(0.) / 1000.,
    }
}

/// A time as the design writes it.
pub fn told_time(seconds: f64) -> String {
    time(seconds.max(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_still_written_shows_up_to_its_last_sentence() {
        let whole = |text: &str| whole_words(&text.to_owned().into()).to_string();
        assert_eq!(whole("It rains. The harb"), "It rains.");
        assert_eq!(whole("It rai"), "");
        assert_eq!(whole("- one\n- tw"), "- one\n");
        assert_eq!(whole("Done.\n"), "Done.\n");
        assert_eq!(whole("Is it? Yes! It is: th"), "Is it? Yes! It is:");
    }
}
