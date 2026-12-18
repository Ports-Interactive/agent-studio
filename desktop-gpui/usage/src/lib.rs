//! Shared account readings and decisions for desktop, Viewer and workflow runs.
//! Time and account identity are explicit inputs. No polling, credentials or storage IO.
mod cache;
mod readings;
mod windows;
pub use cache::*;
pub use readings::*;
pub use windows::*;
