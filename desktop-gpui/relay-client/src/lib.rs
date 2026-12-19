//! Agent Studio's version 1 relay protocol, shared by the desktop host and WebAssembly Viewer.
//! Only the transport and storage adapters depend on the platform. Native futures run on Tokio.
pub mod administration;
#[cfg(target_family = "wasm")]
mod cache;
#[cfg(target_family = "wasm")]
pub use cache::DraftGuard;
mod drafts;
mod history;
mod icons;
mod images;
mod jobs;
mod light;
mod merge;
mod metadata;
mod notifications;
mod replica;
mod transport;
mod wire;
mod workflows;

pub use drafts::merge_drafts;
#[cfg(target_family = "wasm")]
pub use drafts::receipts::DraftReceipts;
pub use images::{image_hash, image_reference, image_type};
pub use jobs::{
    ConnectionStatus, EventCursor, Job, JobStatus, Presence, execution_host, job_target,
};
pub use light::restore as restore_work;
pub use metadata::{assign_account_colors, folder_icon_key};

fn content_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            write!(text, "{byte:02x}").expect("String write");
            text
        })
}

#[cfg(target_family = "wasm")]
pub use replica::handoff::{Handoff, ImportItem, ImportKind, ViewerReview};
#[cfg(not(target_family = "wasm"))]
pub use replica::{Baseline, BaselineRead};
pub use replica::{Changes, Checkpoint, DisplaySource, EditorRow, ImageHold, Replica};
#[cfg(target_family = "wasm")]
pub use transport::SessionListener;
pub use transport::{Binding, DraftStore, Error, Relay, Result, Revision};
#[cfg(not(target_family = "wasm"))]
pub use transport::{DesktopLink, ServiceReply};
