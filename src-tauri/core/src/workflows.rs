//! Workflows (docs/promises/workflows.md), run by the app: docs/decisions/one-core.md. The window
//! drove them until then (src/lib/workflow-client.svelte.ts and the engine it runs), and still does
//! in an app that does not say it runs them, as the browser tests' mocks. Change both together:
//! `differential_tests.rs` compares this module with the window's rules and engine.
pub mod backend;
pub mod calls;
pub mod chat;
pub mod engine;
pub mod host;
pub mod js;
pub mod layout;
pub mod markdown;
pub mod merge;
pub mod mission;
pub mod model;
pub mod prompts;
pub mod saved;
pub mod schedule;
pub mod store;
pub mod studio;
pub mod supervisor;
pub mod templates;
pub mod tools;
pub mod triggers;
pub mod usage;
pub mod watch;

#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod tests;

pub use supervisor::{keep_running, probed, state, window_started, Workflows, EVENT};
