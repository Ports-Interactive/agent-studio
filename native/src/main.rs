// A release opens no console of its own on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// An allocation Windows refuses waits for memory rather than ending the app (the core's memory.rs).
#[cfg(windows)]
#[global_allocator]
static ALLOCATOR: agent_studio_core::memory::Patient = agent_studio_core::memory::Patient;

fn main() {
    std::process::exit(agent_studio_native::run());
}
