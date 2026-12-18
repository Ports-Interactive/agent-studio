//! Agent Studio's version 1 relay protocol, shared by the desktop host and WebAssembly Viewer.
//! Only the transport and storage adapters depend on the platform. Native futures run on Tokio.
#[cfg(target_family = "wasm")]
mod cache;
mod images;
mod jobs;
mod transport;
pub use images::{image_hash, image_reference, image_type};
pub use jobs::{
    ConnectionStatus, EventCursor, Job, JobStatus, Presence, execution_host, job_target,
};
#[cfg(target_family = "wasm")]
pub use transport::SessionListener;
pub use transport::{Binding, DraftStore, Error, Relay, Result, Revision};
