//! Agent Studio's native window (docs/decisions/native-window.md): GPUI draws it over the app's
//! core, which does everything the app does (src-tauri/core).

// The pictures and the tests stand the same sample world up, by the name it has outside.
#[cfg(test)]
extern crate self as agent_studio_native;

pub mod administration;
pub mod alerts;
pub mod assets;
pub mod autostart;
pub mod badge;
pub mod chat;
pub mod client;
pub mod comparisons;
pub mod composer;
pub mod connections;
pub mod context;
pub mod customize;
pub mod desktop;
#[cfg(any(test, feature = "checks"))]
pub mod display;
#[cfg(test)]
mod drawn_tests;
pub mod format;
pub mod frame;
pub mod health;
pub mod history;
pub mod identity;
pub mod instance;
pub mod kit;
pub mod latest;
pub mod look;
pub mod menu_bar;
pub mod model;
pub mod motion;
pub mod now;
pub mod palette;
pub mod panel;
pub mod panels;
pub mod pictures;
pub mod questions;
pub mod reservations;
pub mod resources;
#[cfg(test)]
mod rules;
pub mod screens;
pub mod settings;
pub mod shell;
#[cfg(test)]
mod shell_tests;
pub mod sidebar;
mod start;
mod start_times;
pub mod stops;
#[cfg(test)]
mod testing;
pub mod text;
pub mod tray;
pub mod ui;
pub mod updates;
pub mod usage;
pub mod viewers;
pub mod watchdog;
pub mod web;
pub mod wheel;
pub mod window;
pub mod work;
pub mod workflows;
pub mod worktrees;

pub use start::run;
