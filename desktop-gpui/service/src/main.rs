//! Standalone service host. Does not link the GPUI renderer or a webview.
#[cfg(windows)]
#[global_allocator]
static ALLOCATOR: studio_host::memory::Patient = studio_host::memory::Patient;

fn main() {
    if studio_host::run_helper() {
        return;
    }
    // SAFETY: the native helper early return above creates no threads here.
    if !unsafe { studio_service::run_if_requested() } {
        eprintln!("Set AGENT_STUDIO_SERVER=1 to start the unattended computer.");
        std::process::exit(2);
    }
}
