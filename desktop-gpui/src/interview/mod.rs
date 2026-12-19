//! Run-bound GPUI inputs. A controller supplies live question/receipt events
//! and delivers the emitted responses through the existing authenticated run.
//! An Interview owns all unsent input and private MCP details in memory only.
mod model;
mod view;
pub use view::{Interview, proposed_plan};
#[cfg(test)]
mod tests;
// Keep the 1.x shared validator formatted by its own 2021-edition crate.
#[rustfmt::skip]
#[path = "../../../src-tauri/src/providers/elicitation_schema.rs"]
pub mod schema;
pub use model::{Destination, Response, Target, Ticket};
