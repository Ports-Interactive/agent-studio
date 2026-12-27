//! Where the time of replies and chats went (src/lib/time-report.ts): what is read of it here, and shown
//! in the side panel (`panel/time.rs`).
pub mod apart;
pub mod kinds;
pub mod reading;
#[cfg(test)]
mod reading_tests;
pub mod reads;
pub mod report;
pub mod words;
