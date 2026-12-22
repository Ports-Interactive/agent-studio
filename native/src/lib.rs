//! Agent Studio's native window (docs/MIGRATION-2.0.md): GPUI draws it over the app's core, which
//! does everything the app does (src-tauri/core).
pub mod alerts;
pub mod assets;
pub mod autostart;
pub mod badge;
pub mod chats;
pub mod client;
pub mod desktop;
pub mod health;
pub mod identity;
pub mod instance;
pub mod look;
pub mod motion;
pub mod pictures;
pub mod settings;
pub mod shell;
mod start;
#[cfg(test)]
mod testing;
pub mod tray;
pub mod ui;
pub mod updates;
pub mod watchdog;
pub mod web;
pub mod wheel;
pub mod window;

pub use start::run;
