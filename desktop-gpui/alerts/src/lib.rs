//! Window-local lifecycle notifications, unread markers and power decisions.
//!
//! Read the current chats without serializing the workspace. None of the tracker
//! caches or timers belongs in saved conversations, exports or synchronization.
#[cfg(all(feature = "relay", target_family = "wasm"))]
pub mod browser;
mod content;
mod delivery;
mod notice;
mod routing;
mod tracker;
pub mod watch;
pub use content::{line, markdown_text};
pub use delivery::{Desktop, DesktopSettings, HostRequest};
pub use notice::{Kind, Notice};
pub use routing::{HEARTBEAT_MS, Lease, Read, Router, Target, View};
pub use tracker::monitor::{Completion, Heartbeat, MonitorWatch};
pub use tracker::{
    Batch, MonitorReports, ReportState, Signals, Tracker, awaiting_answer, listed_pending,
    requests_attention,
};

fn timestamp(value: &str) -> Option<u64> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let nanos = OffsetDateTime::parse(value, &Rfc3339)
        .ok()?
        .unix_timestamp_nanos();
    u64::try_from(nanos / 1_000_000).ok()
}
