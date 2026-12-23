//! Where the time of replies and chats went (src/lib/time-report.ts), and the report of it.
mod calls;
pub mod kinds;
mod lists;
pub mod makeup;
mod parts;
pub mod reading;
#[cfg(test)]
mod reading_tests;
pub mod report;
mod rows;
pub mod summary;
#[cfg(test)]
mod tests;
mod timeline;
pub mod window;
pub mod words;
