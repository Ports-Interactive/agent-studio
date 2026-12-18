//! Shared activity history, file changes and subagent views.
mod icons;
pub use icons::{tool_icon, tool_icon_name};
mod agents;
mod background;
mod changes;
mod grammar;
mod groups;
mod live;
mod timeline;
pub use timeline::{Sent, Steer};

use serde_json::Value;

/// The comparison grid shows all changed paths in one count, including
/// memories and newly-created files. Compute it alongside the run statistics
/// off the UI thread, since the saved edits may span the entire conversation.
pub fn file_totals(chat: &studio_domain::Chat) -> (usize, u64, u64) {
    let changes = changes::summarize(chat.messages.iter().map(AsRef::as_ref));
    let (mut count, mut added, mut removed) = (0, 0, 0);
    for path in changes.files.files.iter().chain(&changes.memory.files) {
        count += 1;
        added += path.added.unwrap_or(0);
        removed += path.removed.unwrap_or(0);
    }
    (count, added, removed)
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}
#[cfg(all(test, not(target_family = "wasm")))]
mod reference;
