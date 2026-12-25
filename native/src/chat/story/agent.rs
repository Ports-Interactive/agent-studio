//! The work of a sub-agent as a reply's is read, for the side panel that shows it.
use super::{
    entry::{Shows, entry},
    items::items,
    tree::around,
};
use crate::{
    chat::{Of, Piece},
    kit::el,
    look::HasLook,
    work,
};
use gpui_kit::{App, SharedString};

/// What the sub-agent `id` of the reply `of` said and did, in the pieces of a column.
pub fn agent_work(of: &Of, id: &SharedString, cx: &mut App) -> Vec<Piece> {
    let Some((lane, part)) = work::agent_part(of, id, cx) else {
        return Vec::new();
    };
    let own = cx.own();
    let items = match lane.message(cx) {
        Some(message) => items(message, &part, own.chat.work, own.chat.thoughts),
        None => Vec::new(),
    };
    let count = items.len();
    let entries = items.iter().enumerate().map(|(at, item)| {
        let going = lane.live && at + 1 == count;
        entry(&lane, item, Shows { free: false, going }, cx)
    });
    let entries: Vec<_> = entries.collect();
    let trail = around(|| el("div.trail")).children(entries);
    let story = around(|| el("div.story")).child(trail);
    around(|| el("article.reply")).child(story).pieces([false; 2])
}
