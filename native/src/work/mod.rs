//! What a reply did: its live activity, Work history with every call
//! and its result, reasoning and hooks, the files it edited and the memories, background work, and
//! the footer that says how long it took and what it used.
//!
//! A message's work is worked out of it once and kept up as it reports more (timeline.rs, folding.rs,
//! kept.rs), and pieces.rs makes of it the pieces of the chat's column: a row each. What a reader
//! opened lies outside them (opened.rs). The chat asks for a message's pieces again once
//! `Message::changes` or `generation` moved.
pub mod action;
pub mod changes;
pub mod command;
pub mod compaction;
mod doing;
mod ends;
mod footer;
mod kept;
pub mod known;
pub mod lane;
mod links;
pub mod looks;
mod opened;
pub mod outcome;
pub mod outputs;
pub mod plan;
pub mod printing;
pub mod subagents;
pub mod tally;
pub mod tested;
#[cfg(test)]
mod tests;
pub mod timeline;
pub mod visual;
pub mod within;

pub use changes::edited;
pub use doing::{doing_now, doing_since};
pub use ends::{can_end, end, ends};
pub use footer::{Parted, agents, asides, edited_by, edited_in};
pub use kept::{gone_through, let_go, work as worked_out, worked_before};
pub use links::{failing, open as open_link};
#[cfg(any(test, feature = "checks"))]
pub use opened::open_everything;
pub use opened::{arrived, came, comes, generation, generation_of, opened, opens, told_of};

use crate::{
    chat::Of,
    format::{self, Millis},
    model::{
        ActivityStatus, Agent, Block, HasModel, Message, Status, Tool, background::RunKind,
        limits::limit_of,
    },
};
use gpui_kit::{App, SharedString};
use timeline::Timeline;

/// What `read` makes of the work of the message `of` is about, as far as that is reported now. None
/// once the message has gone.
pub fn timeline_of<R>(of: &Of, cx: &mut App, read: impl FnOnce(&Timeline) -> R) -> Option<R> {
    let work = kept::work(of, cx)?;
    let work = work.borrow();
    Some(read(&work.timeline))
}

/// Whether what stands in the block `at` of the work of the message `of` is about shows there: the work
/// of a reply that runs does, and that of one that ended or told its user what came of it while its
/// Work history is open.
pub fn in_sight(of: &Of, at: usize, cx: &mut App) -> bool {
    let part = timeline_of(of, cx, |timeline| {
        let (part, _) = timeline.place_of(at)?;
        let part = timeline.parts.get(part)?;
        Some((part.key.clone(), part.told.is_some()))
    });
    let (Some((part, told)), Some(message)) = (part.flatten(), of.read(cx)) else {
        return false;
    };
    if message.is_running() && !told {
        return true;
    }
    let limited = limit_of(message).is_some();
    let place = format!("{part}/history");
    opened::left(&of.message, &place, "history", cx).unwrap_or(limited)
}

/// What a call that runs does now, in a few words.
pub fn doing(tool: &Tool) -> SharedString {
    worded(tool, outcome::Outcome::Running)
}

/// What a call does or did, by how it stands (`liveAction` in src/lib/activity-groups.ts): its verb
/// and what it acts on.
fn worded(tool: &Tool, outcome: outcome::Outcome) -> SharedString {
    let does = action::action(tool, outcome, &action::Beside::default());
    let words = [Some(does.verb), does.target].into_iter().flatten();
    let words: Vec<SharedString> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ").into()
}

/// What the sub-agent `agent` of `message`, which works, does now: its latest call, told as done once
/// that ended, or what it said last.
pub fn agent_does(message: &Message, agent: &Agent) -> Option<SharedString> {
    let own = |tool: &&Tool| tool.parent_id.as_ref() == Some(&agent.id);
    // Its reply may have ended, and been taken over by the one that runs.
    let told = |tool: &Tool| worded(tool, outcome::of_tool(tool, Status::Running));
    let does = message.tools().rev().find(own).map(told);
    does.filter(|does| !does.is_empty()).or_else(|| {
        let mut said = agent.messages.iter().flatten().rev();
        said.find_map(|own| first_line(&own.text))
    })
}

/// The first line of a text that says something, without the marks of its Markdown.
pub fn first_line(text: &str) -> Option<SharedString> {
    let lines = text
        .lines()
        .map(|line| line.trim().trim_start_matches(['#', '*', '-', '>', ' ']));
    let line = lines
        .map(|line| line.replace(['`', '*'], ""))
        .find(|line| !line.is_empty())?;
    Some(line.into())
}

/// What the running reply `reply` does now, in a few words, or what it asks.
pub fn does(reply: &Message) -> SharedString {
    if let Some(asks) = reply.asks() {
        return asks;
    }
    let last = reply.blocks.iter().rev().find_map(|block| match block {
        Block::Activity(own) => {
            let tool = own.tool.as_ref()?;
            (tool.status == ActivityStatus::Running).then(|| doing(tool))
        }
        Block::Reasoning(_) => Some("Thinking".into()),
        Block::Markdown { .. } => Some("Writing".into()),
    });
    last.unwrap_or("Thinking".into())
}

/// Since when the running reply `reply` does what it does now: the call it is at, or what it thinks or writes
/// since the last one ended.
pub fn does_since(reply: &Message) -> Option<Millis> {
    let began = format::parse(&reply.created_at)?;
    let own = reply.tools().filter(|tool| tool.parent_id.is_none());
    let mut ended = 0.;
    let mut running = None;
    for tool in own {
        let Some(start) = tool.start_ms.map(|at| at as f64) else {
            continue;
        };
        match tool.status {
            ActivityStatus::Running => running = Some(start),
            _ => ended = f64::max(ended, start + tool.elapsed_ms.unwrap_or_default() as f64),
        }
    }
    Some(began + running.unwrap_or(ended) as Millis)
}

/// Whether a later reply that runs took the message over: its sub-agents and its background work
/// go on for that one.
pub fn is_carried(of: &Of, cx: &App) -> bool {
    subagents::is_carried(&of.chat.read(cx).messages, &of.message)
}

/// What a chat's Monitors do while no reply of it runs (`rowMonitors`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Monitors {
    /// How many go on watching. One a chat of another computer has counts as one, whose computer
    /// says only that some keep the chat going.
    pub running: usize,
    /// None watches any more, but the agent acts on what one reported.
    pub acting: bool,
}

/// What the Monitors of the chat `chat` do now. Whether they keep it at work, so that its completed
/// reply has not finished it, is `Background::keeps`'s to say.
pub fn monitors(chat: &str, cx: &App) -> Monitors {
    let background = cx.model().background.read(cx);
    let Some(host) = background.of(chat) else {
        return Monitors {
            running: usize::from(background.is_kept_elsewhere(chat)),
            acting: false,
        };
    };
    let watches = host.runs.iter().filter(|run| run.kind == RunKind::Monitor);
    let running = watches.count();
    Monitors {
        running,
        acting: running == 0 && host.monitored,
    }
}
