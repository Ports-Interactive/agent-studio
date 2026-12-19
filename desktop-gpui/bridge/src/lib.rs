//! Asynchronous v1 workspace synchronization and job routing for both GPUI targets.
mod api;
pub use api::*;

#[cfg(not(target_family = "wasm"))]
mod leases;
#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(not(target_family = "wasm"))]
use native::Platform;
#[cfg(target_family = "wasm")]
mod viewer;
#[cfg(target_family = "wasm")]
use viewer::Platform;

mod actor;
mod dispatch;
mod receipts;
pub use receipts::Receipt;
#[cfg(any(test, target_family = "wasm"))]
mod preferences;
use actor::{Action, Envelope, start};
