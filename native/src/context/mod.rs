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
    format,
    kit::{El, el, state_dot},
    model::{
        HasModel,
        sources::{Inventory, Kind, Selection, Standing},
    },
};
use gpui_kit::{App, Entity, SharedString};
use sizes::Warning;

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
        let warns = own.filter(|_| list == List::ALL[0]);
        let warns = warns.and_then(|own| mark(&own.warnings(cx))).map(state_dot);
        let count = count.map(|count| el("b").child(count.to_string()));
        let opens = opens.clone();
        el("button")
            .key(SharedString::from(format!("reads/{}", list.name())))
            .child(el("span").child(list.name()))
            .children(warns)
            .children(count)
            .press(move |_, _, cx| opens(list, cx))
    });
    let all = el("div.reads").children(entries);
    // Which profile that is of, and when it was read.
    let from = known
        .and_then(|own| own.read(cx).from())
        .map(|(profile, at)| {
            let when = match format::start_of_day(at) == format::start_of_day(cx.now()) {
                true => format::time(at, format::Look::Time),
                false => format::day(at, cx.now()),
            };
            let own = crate::chat::path(el("span.path").title(profile.clone()), &profile);
            el("p.read-from")
                .says(format!("{profile}, read {when}"))
                .child(own)
                .child(el("time").child(when))
        });
    el("div").child(all).children(from)
}

/// How the instruction files stand that `warnings` are of: cut, or only large.
fn mark(warnings: &[Warning]) -> Option<(&'static str, &'static str)> {
    let cut = warnings.iter().any(|warning| warning.cut.is_some());
    (!warnings.is_empty()).then_some(match cut {
        true => ("--danger", "Instruction files cut"),
        false => ("--warning", "Large instruction files"),
    })
}

/// The same of the chat the window shows, by its files as they were last measured.
pub fn warning(cx: &App) -> Option<(&'static str, &'static str)> {
    let model = cx.model();
    let selection = Selection::next(model.workspace.read(cx), model.next.read(cx), cx)?;
    let measured = model.sources.read(cx).measured(&selection)?.clone();
    mark(&sizes::shown(&measured, &selection, cx))
}

/// Whether a reply of the chat runs.
fn is_running(chat: Option<&str>, cx: &App) -> bool {
    let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
    row.is_some_and(|row| row.running().is_some())
}
