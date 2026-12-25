//! What an agent is given (docs/MIGRATION-2.0.md, ticket 16): its instruction files, skills, MCP servers,
//! memories, hooks and plugins, and the instructions its session recorded. Each is a list that opens
//! inside the side panel (`panel/details.rs`), over what `Reads` keeps while they show.
mod fresh;
mod parts;
mod plugins;
mod prompt;
mod reads;
mod servers;
mod sizes;
#[cfg(test)]
mod tests;

pub use parts::trouble;
pub use reads::{List, Reads};

use crate::{
    kit::{El, el},
    model::{
        HasModel,
        sources::{Inventory, Kind, Standing},
    },
};
use gpui_kit::{App, Entity, SharedString};

/// About how many tokens the instruction files and memories of an inventory take, those the agent reads
/// only as it needs them left out.
pub fn tokens_of(inventory: &Inventory) -> f64 {
    let loaded = inventory.entries.iter().filter(|entry| {
        matches!(entry.kind, Kind::Instructions | Kind::Memories)
            && entry.scoped != Some(true)
            && matches!(entry.status, Standing::Discovered | Standing::Reported)
    });
    loaded
        .map(|entry| sizes::tokens(entry.chars.unwrap_or(0)))
        .sum()
}

/// Shows what the agent of what the window shows is given: a chat's in its side panel, and a new one's in a
/// dialog until it begins.
pub fn open(cx: &mut App) {
    match cx.model().nav.read(cx).chat().cloned() {
        Some(chat) => crate::panel::show_details(&chat, cx),
        None => fresh::show(cx),
    }
}

/// How much of each the agent is given, each of which `opens` as a list.
pub fn lists(
    known: Option<&Entity<Reads>>,
    opens: impl Fn(List, &mut App) + Clone + 'static,
    cx: &App,
) -> El {
    let entries = List::ALL.map(|list| {
        let own = known.map(|own| own.read(cx));
        let count = own.and_then(|own| own.count(list, cx));
        let warns = own
            .filter(|_| list == List::ALL[0])
            .map(|own| own.warnings(cx));
        let warns = warns.filter(|own| !own.is_empty()).map(|own| {
            let cut = own.iter().any(|warning| warning.cut.is_some());
            let color = if cut {
                "background:var(--danger)"
            } else {
                "background:var(--warning)"
            };
            let title = if cut {
                "Instruction files cut"
            } else {
                "Large instruction files"
            };
            el("i.state-dot").style(color).title(title).says(title)
        });
        let count = count.map(|count| el("b").child(count.to_string()));
        let opens = opens.clone();
        el("button")
            .key(SharedString::from(format!("reads/{}", list.name())))
            .child(el("span").child(list.name()))
            .children(warns)
            .children(count)
            .press(move |_, _, cx| opens(list, cx))
    });
    el("div.reads").children(entries)
}

/// Whether a reply of the chat runs.
fn is_running(chat: Option<&str>, cx: &App) -> bool {
    let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
    row.is_some_and(|row| row.running().is_some())
}
