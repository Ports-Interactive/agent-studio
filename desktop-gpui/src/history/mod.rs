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

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}
#[cfg(all(test, not(target_family = "wasm")))]
mod reference;
