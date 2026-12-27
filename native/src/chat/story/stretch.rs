//! The work of a reply under the steps of its plan. What is done folds: by its reader's press, or while
//! the reply runs by what has gone out of sight.
use super::{
    came::score,
    cards::Cards,
    entry::{Shows, card, entry},
    fold,
    items::{self, Item, Stretch, What, chapters, summed, words},
    live, prose,
    step::sign,
    tree::{Node, leaf},
};
use crate::{
    chat::{answer, parts::Part},
    kit::{el, icon, time},
    look::{HasLook, arranged::Work},
    model::Tool,
    ui::made_of,
    viewers,
    work::{lane::Lane, timeline::tool_at},
};
use gpui_kit::{App, SharedString};
use std::rc::Rc;

/// What was done in the part `part` of a reply, by the steps of its plan.
pub fn stretches(lane: &Rc<Lane>, part: &Part, cx: &App) -> Vec<Stretch> {
    let own = cx.own();
    let Some(message) = lane.message(cx) else {
        return Vec::new();
    };
    let work = lane.work.borrow();
    let parts = &work.timeline.parts;
    let Some(part) = parts.iter().find(|own| own.key == part.key) else {
        return Vec::new();
    };
    let shows = own.chat.work;
    let items = items::items(message, part, shows, own.chat.thoughts);
    let chapters = match shows == Work::Read {
        true => chapters(message),
        false => Vec::new(),
    };
    items::stretches(items, &chapters, &part.key)
}

/// The calls some entries stand for.
fn calls(items: &[Item]) -> Vec<usize> {
    let calls = items.iter().flat_map(|item| match &item.what {
        What::Looks(calls) | What::Step(calls) | What::Group(calls) => calls.to_vec(),
        _ => Vec::new(),
    });
    calls.collect()
}

/// The entries of one stretch of a reply's work, open or folded to what it came to, with those of
/// `cards` that its calls made.
pub fn entries(lane: &Rc<Lane>, stretch: Stretch, cards: &mut Cards, cx: &mut App) -> Vec<Node> {
    let Stretch { key, head, items } = stretch;
    let folded = fold::folded(lane, &key, items.len(), cx);
    // What still waits stays in sight.
    let (gone, kept): (Vec<_>, Vec<_>) = items
        .into_iter()
        .enumerate()
        .partition(|(at, item)| *at < folded && !stays(lane, item, cx));
    let gone: Vec<Item> = gone.into_iter().map(|(_, item)| item).collect();
    let over = head.as_ref().is_some_and(|head| head.to.is_some());
    let all = over && kept.is_empty() && !gone.is_empty();
    let sum = lane.message(cx).map(|message| {
        let failed = |tool: &Tool| Some(score(lane, message, tool, cx)?.failed);
        summed(message, &calls(&gone), lane.folder(cx).as_deref(), failed)
    });
    let sum = SharedString::from(sum.unwrap_or_default());
    let name = fold::name(&key);
    let mut leaves: Vec<Node> = Vec::new();
    // Those of what is folded are folded with it.
    for call in calls(&gone) {
        drop(card_of(lane, call, cards, cx));
    }
    if let Some(head) = head {
        let took = head.to.map(|to| (to - head.from) as f64 / 1000.);
        let version = made_of((
            &head.title,
            over,
            all,
            all.then_some(&sum),
            took.map(f64::to_bits),
        ));
        let sign_of: fn() -> crate::kit::El = match all {
            true => || el("section.en.chapter.folded"),
            false => || el("section.en.chapter"),
        };
        let (flips, name, sum) = (lane.clone(), name.clone(), sum.clone());
        let title = head.title;
        leaves.push(
            leaf(lane.key(&key), version, sign_of, move |own, _, _| {
                let own = own.child(match over {
                    true => sign("check", false, false, false).class("ok"),
                    false => sign("flag", false, false, false),
                });
                if !over {
                    let title = el("b").child(title.clone());
                    return own.child(el("h4.ch-head").child(title));
                }
                let (lane, name) = (flips.clone(), name.clone());
                let turn = icon("chevron-right", 13.)
                    .class("turn")
                    .class_if(!all, "down");
                let head = el("button.ch-head")
                    .key(lane.key(&name))
                    .expanded(!all)
                    .child(el("b").child(title.clone()))
                    .children(all.then(|| el("span").child(sum.clone())))
                    .child(turn)
                    .child(el("time").child(time(took.unwrap_or(0.).max(1.))));
                own.child(head.press(move |_, _, cx| fold::set(&lane, &name, all, cx)))
            })
            .told_whole()
            .into(),
        );
    }
    if !all && !gone.is_empty() {
        let took = lane.message(cx).map(|message| {
            let from = gone.iter().find_map(|item| item.from).unwrap_or(0);
            let till = calls(&gone).into_iter().filter_map(|at| {
                let tool = tool_at(message, at)?;
                Some(tool.start_ms? + tool.elapsed_ms.unwrap_or(0))
            });
            till.max().unwrap_or(from).saturating_sub(from) as f64 / 1000.
        });
        let took = took.unwrap_or(0.).max(1.);
        let flips = lane.clone();
        leaves.push(
            leaf(
                lane.key(format_args!("{key}/sum")),
                made_of((&sum, took.to_bits())),
                || el("section.en.folded"),
                move |own, _, _| {
                    let (lane, name) = (flips.clone(), name.clone());
                    let head = el("button.ch-head")
                        .key(lane.key(&name))
                        .expanded(false)
                        .child(el("span").child(sum.clone()))
                        .child(el("time").child(time(took)));
                    own.child(sign("chevron-right", true, false, false))
                        .child(head.press(move |_, _, cx| fold::set(&lane, &name, true, cx)))
                },
            )
            .told_whole()
            .into(),
        );
    }
    for (_, item) in &kept {
        let own = match &item.what {
            What::Sent(stand) => Some(sent(lane, *stand, cx)),
            What::Said(at) => placing(lane, item, *at, cx),
            What::Step(calls) => match calls[..] {
                [call] => card_of(lane, call, cards, cx),
                _ => None,
            },
            _ => None,
        };
        if let Some(own) = own {
            leaves.extend(own);
            continue;
        }
        if let What::Group(calls) = &item.what {
            leaves.extend(grouped(lane, item, calls, cards, cx));
            continue;
        }
        let going = goes_on(lane, item, cx);
        leaves.push(entry(lane, item, Shows { free: false, going }, cx).into());
    }
    leaves
}

/// The steps of the entry `item`, summed up in a line: what made a card has that in its place, and those
/// after it are summed up by themselves. The one it is at is told below them all.
fn grouped(
    lane: &Rc<Lane>,
    item: &Item,
    calls: &[usize],
    cards: &mut Cards,
    cx: &mut App,
) -> Vec<Node> {
    let hidden = cx.own().chat.work == Work::Line;
    let now = live::told(lane, cx);
    let mut nodes: Vec<Node> = Vec::new();
    let mut runs: Vec<usize> = Vec::new();
    let shows = Shows {
        free: false,
        going: false,
    };
    let sum = |runs: &mut Vec<usize>, nodes: &mut Vec<Node>, cx: &mut App| {
        let Some(first) = runs.first().copied() else {
            return;
        };
        if hidden {
            return runs.clear();
        }
        let begins = calls.first() == Some(&first);
        let key = match lane.message(cx).and_then(|message| tool_at(message, first)) {
            Some(tool) if !begins => format!("call:{}", tool.id).into(),
            _ => item.key.clone(),
        };
        let own = Item {
            key,
            stamp: made_of((item.stamp, runs.as_slice())),
            what: What::Group(std::mem::take(runs).into()),
            from: item.from,
        };
        nodes.push(entry(lane, &own, shows, cx).into());
    };
    for call in calls {
        match card_of(lane, *call, cards, cx) {
            Some(card) => {
                sum(&mut runs, &mut nodes, cx);
                nodes.extend(card);
            }
            None if now == Some(*call) => {}
            None => runs.push(*call),
        }
    }
    sum(&mut runs, &mut nodes, cx);
    nodes
}

/// The card of what the call at `at` made or makes, in place of its line.
fn card_of(lane: &Lane, at: usize, cards: &mut Cards, cx: &App) -> Option<Vec<Node>> {
    let tool = tool_at(lane.message(cx)?, at)?;
    // What it sends the user, until that is there.
    let coming = viewers::coming(&lane.of, tool);
    let coming = coming.map(|piece| vec![card(piece, false).into()]);
    coming.or_else(|| cards.take(tool))
}

/// What the calls of the stand at `stand` sent the user.
fn sent(lane: &Lane, stand: usize, cx: &mut App) -> Vec<Node> {
    let markers = {
        let work = lane.work.borrow();
        let stand = work.timeline.places.stands.get(stand);
        stand.map(|stand| stand.markers.clone()).unwrap_or_default()
    };
    let pieces = markers
        .iter()
        .flat_map(|marker| answer::placed(&lane.of, marker, cx));
    pieces.map(|piece| card(piece, false).into()).collect()
}

/// What the agent said at the block `at`, where that places something.
fn placing(lane: &Lane, item: &Item, at: usize, cx: &mut App) -> Option<Vec<Node>> {
    if lane.agent.is_some() {
        return None;
    }
    let markers = {
        let work = lane.work.borrow();
        work.timeline.places.of_comment(at)?.to_vec()
    };
    let text = words(lane.message(cx)?, at);
    let pieces = answer::commented(&lane.of, &item.key, &text, &markers, cx);
    Some(prose(pieces, false))
}

/// Whether an entry is what the agent is still at: the last thing it thinks or says.
fn goes_on(lane: &Lane, item: &Item, cx: &App) -> bool {
    let (What::Thought(at) | What::Said(at)) = &item.what else {
        return false;
    };
    let last =
        |message: &crate::model::Message| message.is_running() && message.blocks.len() == at + 1;
    lane.message(cx).is_some_and(last)
}

/// Whether an entry stays in sight as those around it fold: a compaction under way.
fn stays(lane: &Lane, item: &Item, cx: &App) -> bool {
    let What::Compaction(at) = &item.what else {
        return false;
    };
    let runs = lane.message(cx).and_then(|message| {
        let own = message.compactions.get(*at)?;
        Some(message.is_running() && crate::work::compaction::is_running(own))
    });
    runs == Some(true)
}
