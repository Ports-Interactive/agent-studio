//! Desktop platform services. No GPUI, renderer or host runtime is required.
#[cfg(any(windows, test))]
mod badges {
    include!(concat!(env!("OUT_DIR"), "/badges.rs"));
}
mod window_health {
    include!(concat!(env!("OUT_DIR"), "/window_health.rs"));
}

mod dialogs;
mod settings;
mod shell;
mod watchdog;
#[cfg(windows)]
mod windows_shell;

pub use dialogs::{Dialog, FileType, Selection};
pub use settings::WindowBehavior;
pub use shell::{activate_existing, Event, Options, Shell};
pub use watchdog::{run_helper, PendingCall};
pub use window_health::{PageHealth, Reason};
