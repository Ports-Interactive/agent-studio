//! Portable Agent Studio state. Neither platform's files, threads nor GUI types belong here.
mod abandoned;
pub use abandoned::*;
pub mod accounts;
pub mod catalog;
pub mod compaction;
pub mod content;
mod drafts;
mod encoding;
pub mod gallery;
pub mod instructions;
pub mod limits;
pub mod providers;
pub mod replies;
pub use encoding::PatchWriter;
mod events;
pub use drafts::*;
mod history;
mod model;
pub mod naming;
mod navigation;
mod order;
pub use navigation::*;
pub use order::*;
mod queue;
pub use queue::*;
mod parked;
pub use parked::*;
mod store;
pub use events::*;
pub use history::*;
pub use model::*;
pub use store::*;

use web_time::{SystemTime, UNIX_EPOCH};

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn iso(ms: u64) -> String {
    let utc = time::OffsetDateTime::from_unix_timestamp((ms / 1000) as i64)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        utc.year(),
        utc.month() as u8,
        utc.day(),
        utc.hour(),
        utc.minute(),
        utc.second(),
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_and_identity() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1709164800123), "2024-02-29T00:00:00.123Z");
        assert_eq!(iso(1735689599999), "2024-12-31T23:59:59.999Z");
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_ne!(id, new_id());
    }
}
