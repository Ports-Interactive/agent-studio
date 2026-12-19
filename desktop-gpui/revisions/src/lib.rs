//! Transcript operations shared by both GPUI windows. The caller schedules
//! full-history work off the render path and owns transport and persistence.
mod catalog;
mod files;
mod history;
mod imported;
pub use catalog::*;
pub use files::*;
pub use history::*;
pub use imported::*;
pub type Result<T> = std::result::Result<T, String>;
