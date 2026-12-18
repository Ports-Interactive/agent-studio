//! Session-only Model context inspection, plugin and MCP management.
//! The GPUI adapter and host transport are separate from these state machines.

mod actions;
mod inventory;
mod model;
mod shared;
mod warnings;

pub use model::*;
pub use shared::{Committed, SharedContext, SharedRow, shared_choice};
pub use warnings::{Badge, Cut, Warning, badge, instruction_warnings};
