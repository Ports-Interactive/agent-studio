//! Agent Studio's native services, shared with the existing desktop.
//!
//! Call [run_helper] at the top of the desktop's main function, before opening a window.
//! [Client::start] launches the same executable in a separate, explicitly scoped process.
//! A run's [Reply::Event] messages precede its one [Reply::Done] on the returned channel.

// The shared services name the framework that provided these interfaces in the 1.x
// desktop. Here they resolve to Rust state, channels, URL parsing and Tokio. Neither
// Tauri nor a renderer is linked into the host.
extern crate self as tauri;
extern crate self as tauri_plugin_opener;
pub use http;
pub use url::Url;

mod authority;
mod client;
mod diagnostics;
mod durable;
mod export;
mod history;
mod installed;
#[cfg(test)]
mod interruption;
mod ipc;
mod isolation;
mod legacy_backup;
#[cfg(test)]
mod preview_tests;
mod profile;
mod receipts;
mod recovered;
mod runtime;
mod services;
#[cfg(windows)]
mod sharing;
mod terminal;
mod wire;

pub use client::{Client, DeviceHistory, Port, Reply};
pub use export::WorkspaceExport;
pub use profile::desktop_profile;
pub use server::{Service, CHECK as SERVICE_CHECK, CHECKED as SERVICE_CHECKED};
pub use terminal::transfer::{
    TransferDecision, TransferNotice, TransferOwner, TransferSource, EVENT as TRANSFER_EVENT,
};
pub use terminal::TerminalPermissions;
// The GPUI window can serve the constant sandbox bootstrap directly. Never inject a
// user's HTML into the privileged parent or register native commands on the frame.
pub use artifacts::{response as artifact_response, BOOTSTRAP, FRAME_CSP, PAGE_CSP};
use ipc::Channel;
use services::{AppHandle, Emitter, Manager, OpenerExt, Runtime, State};

mod async_runtime {
    use std::{future::Future, sync::OnceLock};
    use tokio::runtime::Handle;
    pub use tokio::task::JoinHandle;

    static HOST: OnceLock<Handle> = OnceLock::new();

    pub fn install(handle: &Handle) {
        HOST.set(handle.clone()).expect("one runtime per process");
    }

    /// System callbacks, job monitors and blocking workers can dispatch outside an async
    /// context. Keep the host's executor available to those threads too.
    fn handle() -> Handle {
        if let Ok(current) = Handle::try_current() {
            return current;
        }
        #[cfg(test)]
        if HOST.get().is_none() {
            // Some inherited tests start the broker from a normal test thread.
            static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
            return RUNTIME
                .get_or_init(|| tokio::runtime::Runtime::new().unwrap())
                .handle()
                .clone();
        }
        HOST.get().expect("native runtime is running").clone()
    }

    pub fn spawn<F: Future + Send + 'static>(task: F) -> JoinHandle<F::Output>
    where
        F::Output: Send + 'static,
    {
        handle().spawn(task)
    }
    pub fn spawn_blocking<F, T>(work: F) -> JoinHandle<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        handle().spawn_blocking(work)
    }
}

/// Diagnostics should identify the source file, without embedding a build machine's
/// checkout, user name, Cargo cache, target directory or profile path.
fn source_file(path: &str) -> &str {
    path.rsplit_once("/legacy/src-tauri/")
        .map(|(_, file)| file)
        .unwrap_or_else(|| path.rsplit(['/', '\\']).next().unwrap_or(path))
}

mod tray {
    use crate::{AppHandle, Emitter};
    pub fn show_window(app: &AppHandle) {
        let _ = app.emit("studio-show-window", ());
    }
}

mod appearance {
    include!(concat!(
        env!("OUT_DIR"),
        "/legacy/src-tauri/src/appearance.rs"
    ));
    #[test]
    fn font_list_keeps_family_names_and_spacing() {
        let fonts = listed(fontconfig(
            "Mono Family\t100\nSans Family\t0\nMono Family\t0\n",
        ));
        assert_eq!(fonts.len(), 2);
        assert_eq!(fonts[0].family, "Mono Family");
        assert!(fonts[0].mono);
        assert!(!fonts[1].mono);
    }
}
mod window_health {
    include!(concat!(
        env!("OUT_DIR"),
        "/legacy/src-tauri/src/window_health.rs"
    ));
}
mod watchdog {
    include!(concat!(
        env!("OUT_DIR"),
        "/legacy/src-tauri/src/watchdog.rs"
    ));
}
mod window_recovery {
    #[cfg(test)]
    include!(concat!(
        env!("OUT_DIR"),
        "/legacy/src-tauri/src/window_recovery.rs"
    ));
    pub fn shown(app: &crate::AppHandle) -> bool {
        app.visible()
    }
}
include!(concat!(env!("OUT_DIR"), "/legacy/src-tauri/src/entry.rs"));

const HELPER: &str = "--studio-native-host";
const SERVICE_HELPER: &str = "--studio-service-host";
// package.mjs checks for this complete marker before it will run a build.
// A release optimizer can otherwise fold an OsString comparison into two
// overlapping immediate words, removing the contiguous byte sequence.
#[used]
static STARTUP_PROBE: &str = "--check-startup";
#[cfg(unix)]
const DOWNLOADS: &str = "--studio-native-downloads";
#[cfg(unix)]
const HOME: &str = "--studio-folder-home";

/// Returns false for a normal GUI launch. Helper processes must never open a window.
pub fn run_helper() -> bool {
    let mut args = std::env::args_os().skip(1);
    let Some(mode) = args.next() else {
        return false;
    };
    if mode == std::hint::black_box(STARTUP_PROBE) {
        // This entry point is also used by the Windows launcher. Probe only
        // the intended directory, before any profile, CLI or window opens.
        let ok = args.next().is_none() && profile::startup_probe().is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    #[cfg(windows)]
    if mode == sharing::ARG {
        std::process::exit(if sharing::enter(args).is_ok() { 0 } else { 2 });
    }
    if mode == reservations::codex_gate::GATE_ARG {
        std::process::exit(reservations::codex_gate::gate_main());
    }
    if mode == providers::gemini_mcp::RELAY_ARG {
        std::process::exit(providers::gemini_mcp::relay_main());
    }
    if mode != HELPER && mode != SERVICE_HELPER {
        return false;
    }
    let root = args.next().map(std::path::PathBuf::from);
    let window = args.next().and_then(|id| id.to_str()?.parse::<u32>().ok());
    let cli = args.next().map(std::path::PathBuf::from);
    #[cfg(unix)]
    let cli = if cli.as_deref() == Some(std::path::Path::new(HOME)) {
        if let Some(home) = args.next().map(std::path::PathBuf::from) {
            let _ = profile::FOLDER_HOME.set(home);
        }
        args.next().map(std::path::PathBuf::from)
    } else {
        cli
    };
    #[cfg(unix)]
    let (cli, downloads) = if cli.as_deref() == Some(std::path::Path::new(DOWNLOADS)) {
        (None, args.next().map(std::path::PathBuf::from))
    } else {
        (cli, None)
    };
    #[cfg(not(unix))]
    let downloads = None;
    let result = match (root, window, args.next()) {
        (Some(root), Some(window), None) => {
            let init = if mode == SERVICE_HELPER {
                server::receive(&root, cli.as_deref())
            } else {
                Ok(())
            };
            init.and_then(|()| runtime::serve(root, window, cli, downloads))
        }
        _ => Err("Invalid native host arguments".to_owned()),
    };
    if let Err(error) = result {
        let _ = wire::write(
            &mut std::io::stdout().lock(),
            &wire::Frame::<wire::Payload>::Started(Err(error)),
        );
    }
    true
}
