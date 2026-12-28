//! What of a running reply's work is folded, and how fast more of it comes: what is done folds once it
//! has gone out of sight, so that nothing one reads moves by it, and what is new comes every few seconds
//! at most, so that it can be read.
use super::{items::Stretch, reply, stops::is_open, stretch::stretches};
use crate::{
    chat::{Of, changed, parts::divided},
    look::{
        HasLook,
        arranged::{Folds, Pace, Work as Shows},
    },
    work::{self, lane::Lane},
};
use gpui_kit::{App, SharedString, Task};
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How often what is new comes at most, read calmly.
const EVERY: Duration = Duration::from_millis(3200);
/// All of a stretch, however much is in it.
const ALL: usize = usize::MAX;

/// What a running reply's story keeps from one time it is drawn to the next.
#[derive(Default)]
pub struct Reads {
    /// How many entries of each stretch are folded, from its first.
    cuts: HashMap<SharedString, usize>,
    /// How many entries show, and since when.
    shown: Option<(usize, Instant)>,
    /// Has the others shown once their time comes.
    waits: Option<Task<()>>,
}

/// The name a stretch is open or folded under by its reader's press.
pub fn name(stretch: &str) -> SharedString {
    format!("stretch:{stretch}").into()
}

/// Opens or folds a stretch.
pub fn set(lane: &Lane, name: &SharedString, open: bool, cx: &mut App) {
    lane.set_open(name, open, cx);
}

/// How many entries of the stretch `key` are folded, of the `count` in it.
pub fn folded(lane: &Lane, key: &SharedString, count: usize, cx: &App) -> usize {
    // Summed up, there is nothing left to fold.
    if cx.own().chat.work != Shows::Read {
        return 0;
    }
    if let Some(open) = lane.left(&name(key), cx) {
        return if open { 0 } else { count };
    }
    if !is_open(&lane.of, cx) || cx.own().chat.folds != Folds::Steps {
        return 0;
    }
    let work = lane.work.borrow();
    work.reads.cuts.get(key).copied().unwrap_or(0).min(count)
}

/// Every step of the plan that is done folds, as one opens a chat whose reply still runs.
pub fn fold_done(of: &Of, cx: &mut App) {
    let Some(work) = work::worked_out(of, cx) else {
        return;
    };
    let Some(divided) = divided(of, cx) else {
        return;
    };
    if !is_open(of, cx) {
        return;
    }
    for part in &divided.parts {
        let lane = Lane::reading(of, &work, part.key.clone(), true);
        for stretch in stretches(&lane, part, cx) {
            if stretch.head.is_some_and(|head| head.to.is_some()) {
                work.borrow_mut().reads.cuts.insert(stretch.key, ALL);
            }
        }
    }
}

/// Has the work of the reply `of`, the message at `at`, which just ended, stay open where a reader who went up from
/// its end would lose what they look at: they read on. `shown` are the pieces of the work on screen, by their names
/// and those of the texts they begin. The answer, which was among them as it was written, shows without that, and so
/// does what it sent the user last.
pub fn keep_open(of: &Of, at: usize, shown: &[(SharedString, Option<SharedString>)], cx: &mut App) {
    if shown.is_empty() || is_open(of, cx) {
        return;
    }
    let folded = reply(of, at, cx).map(|own| own.pieces([false; 2]));
    let stays = |(key, text): &(SharedString, Option<SharedString>)| {
        let mut left = folded.iter().flatten();
        left.any(|piece| piece.key == *key || text.is_some() && piece.text == *text)
    };
    if shown.iter().all(stays) {
        return;
    }
    let Some((work, divided)) = work::worked_out(of, cx).zip(divided(of, cx)) else {
        return;
    };
    // The part of the work that has it, of those its steers and messages divide it into.
    let lanes = divided.parts.iter();
    let lanes = lanes.map(|part| Lane::reading(of, &work, part.key.clone(), false));
    let lanes: Vec<_> = lanes.collect();
    let holds = |lane: &&Rc<Lane>| shown.iter().any(|(key, _)| key.starts_with(&*lane.key("")));
    // Each begins as the one before it does.
    if let Some(lane) = lanes.iter().rev().find(holds).or(lanes.last()) {
        lane.set_open(&"history".into(), true, cx);
    }
}

/// Folds the entries of the running reply `of` that lie wholly above the view: those before the entry
/// whose piece is `first`. Whether that changes anything.
pub fn fold_above(of: &Of, first: &str, cx: &mut App) -> bool {
    let own = cx.own();
    if own.chat.folds != Folds::Steps || own.chat.work != Shows::Read {
        return false;
    }
    let Some(work) = work::worked_out(of, cx) else {
        return false;
    };
    let Some(divided) = divided(of, cx) else {
        return false;
    };
    let Some(part) = divided.parts.last() else {
        return false;
    };
    let lane = Lane::reading(of, &work, part.key.clone(), true);
    let all = stretches(&lane, part, cx);
    let holds = |stretch: &Stretch| {
        let mut own = stretch
            .items
            .iter()
            .map(|item| &item.key)
            .chain([&stretch.key]);
        own.any(|key| *lane.key(key) == *first)
    };
    // The view begins with something else, so that nobody knows what of it is above.
    if !all.iter().any(holds) {
        return false;
    }
    let mut did = false;
    for stretch in all {
        let count = stretch.items.len();
        let keys = stretch.items.iter().map(|item| lane.key(&item.key));
        let reached = keys.into_iter().position(|key| *key == *first);
        // Its own heading in sight, all of it is.
        let in_sight = *lane.key(&stretch.key) == *first;
        if !in_sight && lane.left(&name(&stretch.key), cx) != Some(true) {
            let over = stretch.head.as_ref().is_some_and(|head| head.to.is_some());
            let cut = reached.unwrap_or(count);
            let mut work = work.borrow_mut();
            let had = work.reads.cuts.get(&stretch.key).copied().unwrap_or(0);
            let whole = over && cut == count;
            // One or two that fold would only change the line above them.
            if cut > had && (cut - had > 2 || whole) {
                work.reads
                    .cuts
                    .insert(stretch.key, if whole { ALL } else { cut });
                did = true;
            }
        }
        if reached.is_some() || in_sight {
            break;
        }
    }
    did
}

/// Has the entries of the reply `of` that are drawn next be all there are, and what is new count its time from then:
/// whoever reads it was away as they came. One nobody has seen yet has none that wait.
pub fn shows_all(of: &Of, cx: &mut App) {
    let Some(work) = work::worked_before(of, cx) else {
        return;
    };
    let reads = &mut work.borrow_mut().reads;
    reads.waits = None;
    if reads.shown.take().is_some() {
        // Its entries are made anew, and those say from when on.
        work::comes(of, cx);
    }
}

/// The entries that show now of `stretches`, and whether more wait for their time.
pub fn paced(of: &Of, stretches: Vec<Stretch>, cx: &mut App) -> (Vec<Stretch>, bool) {
    let count: usize = stretches.iter().map(|stretch| stretch.items.len()).sum();
    let Some(work) = work::worked_out(of, cx) else {
        return (stretches, false);
    };
    if cx.own().acts.pace == Pace::Live || cx.reduce_motion() {
        work.borrow_mut().reads.shown = None;
        return (stretches, false);
    }
    let now = cx.background_executor().now();
    let work = &mut *work.borrow_mut();
    let (shows, since) = work.reads.shown.unwrap_or((count, now));
    let due = now.saturating_duration_since(since) >= EVERY;
    let shows = if due || shows > count { count } else { shows };
    let since = if due { now } else { since };
    work.reads.shown = Some((shows, since));
    if shows == count {
        work.reads.waits = None;
        return (stretches, false);
    }
    if work.reads.waits.is_none() {
        let (chat, left) = (
            of.chat_id.clone(),
            EVERY - now.saturating_duration_since(since),
        );
        work.reads.waits = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(left).await;
            cx.update(|cx| changed(&chat, cx));
        }));
    }
    let mut left = shows;
    let mut shown = Vec::with_capacity(stretches.len());
    for mut stretch in stretches {
        if left == 0 && !shown.is_empty() {
            break;
        }
        stretch.items.truncate(left);
        left -= stretch.items.len();
        shown.push(stretch);
    }
    (shown, true)
}
