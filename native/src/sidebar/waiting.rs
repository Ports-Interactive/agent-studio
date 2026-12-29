//! What waits for the user, which the badge on the app's icon tells of: each chat of Chats whose turn is theirs, as
//! `listedPendingCount` (src/lib/comparisons.ts) counts them, and each run of a workflow that asks them something.
//! Reading a chat says no more than that it was read, or seen to have failed: it leaves as it works again, or is moved
//! to History, and what it asks waits until it is answered. Where one stands in Now goes by its light instead, which
//! goes out as it is read.
use super::{
    faces::failed_last,
    lights::{self, Light, State},
    lines::Standing,
    state::board,
    watch::watch,
};
use crate::{
    badge::Waiting,
    model::{HasModel, Message, Row, cut_off},
    workflows,
};
use gpui_kit::{App, SharedString};
use std::collections::HashMap;

/// What a chat that waits for its user has for them: of several the last of these.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Has {
    /// Nothing they have not read.
    Seen,
    /// Something they have never read.
    News,
    /// A question they have yet to answer, a chat a stop cut off, a command that waits for PowerShell,
    /// which does not start, or a reply that failed, which they have never seen.
    Need,
}

/// What waits. `lit` are the chats of Chats with their lights in Now, and `runs` those that stand there.
pub fn counted(
    lit: Vec<(Option<Standing>, SharedString, Light)>,
    runs: &[(Standing, workflows::Listed)],
    cx: &mut App,
) -> Waiting {
    let lit = lit.into_iter().map(|(_, id, light)| (id, light));
    let mut lit: HashMap<SharedString, Light> = lit.collect();
    // Each chat that counts.
    let mut waits: HashMap<SharedString, Has> = HashMap::new();
    for Used { id, host, asks } in in_use(cx) {
        let has = match host {
            // What it did is that chat's to tell, wherever it has a row. What it asks is its user's to answer, for
            // which that chat counts, once however many ask.
            Some(_) => asks.then_some(Has::Need),
            None => {
                let light = lit.remove(&id);
                let light = light.unwrap_or_else(|| lights::in_now(&id, cx));
                match light.state {
                    Some(State::Asks | State::CutOff | State::Hangs) => Some(Has::Need),
                    _ if !is_turn(&id, &light, cx) => None,
                    _ => Some(match lights::news(&id, cx) {
                        Some(State::Failed) => Has::Need,
                        Some(_) => Has::News,
                        None => Has::Seen,
                    }),
                }
            }
        };
        if let Some(has) = has {
            let own = waits.entry(host.unwrap_or(id)).or_insert(has);
            *own = has.max(*own);
        }
    }
    let count = |what: Has| waits.values().filter(|has| **has == what).count();
    let asking = runs.iter().filter(|own| own.0 == Standing::Needs).count();
    Waiting {
        needs: count(Has::Need) + asking,
        unread: count(Has::News),
        read: count(Has::Seen),
    }
}

/// A chat in use.
struct Used {
    id: SharedString,
    /// The topmost chat in use that it works for, whose agent started it or the one that did.
    host: Option<SharedString>,
    /// It works for that one, and needs its user itself: it asks them something, a stop cut it off and not
    /// the chat it works for, or its command waits for PowerShell, which does not start.
    asks: bool,
}

/// The chats in use as the lists have them: none of a workflow's own, and a comparison by its first run.
fn in_use(cx: &mut App) -> Vec<Used> {
    let board = board(cx);
    let board = board.borrow();
    let workspace = cx.model().workspace.read(cx);
    let is_used = |row: &Row| !row.archived && !board.hidden.contains(&row.id);
    let host = |row: &Row| {
        let above = board.starters.above(&row.id).into_iter().rev();
        let mut above = above.map(|id| board.compared.row(id));
        above.find(|id| *id != row.id && workspace.row(id).is_some_and(is_used))
    };
    let used = workspace.all().in_use().filter(|row| is_used(row));
    let used = used.filter(|row| !board.compared.is_later_run(&row.id));
    let computer = cx.model().computer.read(cx);
    let restarts = computer.restart().is_some();
    let needs = |row: &Row| {
        row.running().is_some_and(Message::awaits_answer)
            || computer.waits_since(&row.id).is_some()
            || !restarts && cut_off::waits(row, |id| workspace.row(id))
    };
    let used = used.map(|row| {
        let host = host(row);
        Used {
            id: row.id.clone(),
            asks: host.is_some() && needs(row),
            host,
        }
    });
    used.collect()
}

/// Whether it is the user's turn in the chat `id`, which asks them nothing and whose light in Now is `light`, read or
/// not.
fn is_turn(id: &SharedString, light: &Light, cx: &mut App) -> bool {
    let runs = board(cx).borrow().compared.runs(id);
    let watch = watch(cx);
    let (failed, others_go_on) = {
        let workspace = cx.model().workspace.read(cx);
        let runs = || runs.iter().filter_map(|run| workspace.row(run));
        let monitored = watch.read(cx).monitored();
        let goes_on = |run: &Row| monitored.contains(&run.id) && !failed_last(run);
        (runs().any(failed_last), runs().any(goes_on))
    };
    // A comparison has ended once all of its runs have, whatever became of one of them.
    if others_go_on {
        return false;
    }
    match light.state {
        // A reply that failed needs them whatever of its own chat still runs, which its light says only until they saw
        // that.
        Some(State::Works | State::Waits(_)) => {
            failed && lights::if_unread(id, cx).state == Some(State::Failed)
        }
        _ => true,
    }
}
