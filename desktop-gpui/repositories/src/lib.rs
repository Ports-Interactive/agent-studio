//! Branches, per-chat worktrees and comparisons shared by GPUI and WebAssembly.
//! The host owns Git, disk space checks and all paths of the managed worktrees.
//! The window owns conversation data, persistence and the provider sessions.
mod checkout;
mod comparisons;
mod controller;
mod plan;
pub use checkout::*;
pub use comparisons::*;
pub use controller::*;
pub use plan::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub type Result<T> = std::result::Result<T, String>;

fn response<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| "Invalid repository response.".into())
}

fn nonempty(value: &str) -> Result<()> {
    if value.is_empty() {
        Err("Missing repository data.".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
