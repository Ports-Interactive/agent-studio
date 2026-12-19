//! Shared static and dynamic workflows. The Viewer reads and controls runs.
//! Eligible native installations drive them under a store lease.
mod api;
mod commands;
mod graph;
mod hours;
pub mod layout;
mod merge;
mod model;
mod presets;
mod prompts;
mod run;
mod schedule;
mod service;
mod switch;
mod templates;
mod tree;
mod watch;
pub use merge::*;
pub use presets::*;
pub use prompts::*;
pub use run::*;
pub use schedule::*;
pub use service::WorkflowService;
#[cfg(not(target_family = "wasm"))]
use switch::AccountSwitch;
pub use switch::switched_settings;
pub use templates::*;
pub use tree::WorkflowValue;
pub use watch::*;
mod store;
pub use store::{
    EVENTS_PER_FILE, LeaseResult, ListResult, PutResult, ReadDoc, ReadResult, WorkflowStore,
    Written,
};
mod summary;
mod validation;
pub use api::*;
pub use graph::*;
pub use hours::*;
pub use model::*;
pub use summary::{answer_text, question_request, summarize};
pub use validation::{RUN_STATUSES, TASK_STATUSES, node_id_valid, node_key_valid};
