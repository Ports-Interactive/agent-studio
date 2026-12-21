//! The desktop window as the interface the core runs in (core/src/app.rs): pages open in the browser
//! through Tauri's opener, alerts are the system's own (alerts.rs), and what the app measures for
//! it is read while the window shows. What the core tells reaches the page through the window's
//! connection to the app's API (forward.rs). The window's own commands take the core as their
//! `Core` argument, and its modules reach it with `CoreExt::core`.
use agent_studio_core::app::{Alert, App, Interface};
use std::{
    ops::Deref,
    sync::{Arc, OnceLock},
};
use tauri::{
    ipc::{CommandArg, CommandItem, InvokeError},
    AppHandle, Manager, Runtime,
};

/// The desktop window, as the core's interface: the core starts before Tauri builds the window's
/// app, and nothing it says before then has a page to reach.
#[derive(Clone, Default)]
pub struct Desktop(Arc<OnceLock<AppHandle>>);

impl Desktop {
    /// The window's app, from its setup on.
    pub fn attach(&self, app: AppHandle) {
        let _ = self.0.set(app);
    }

    fn app(&self) -> Result<&AppHandle, String> {
        self.0
            .get()
            .ok_or_else(|| "The window has not started.".into())
    }
}

impl Interface for Desktop {
    fn open_url(&self, url: &str) -> bool {
        use tauri_plugin_opener::OpenerExt;
        self.app()
            .is_ok_and(|app| app.opener().open_url(url, None::<&str>).is_ok())
    }

    fn prepare_alerts(&self) -> Result<(), String> {
        crate::alerts::prepare(self.app()?)
    }

    fn alert(&self, alert: &Alert) -> Result<(), String> {
        crate::alerts::show(self.app()?, alert)
    }

    fn chime(&self) -> Result<(), String> {
        crate::alerts::chime()
    }

    // A window hidden in the tray tells its page it shows: nothing is read for nobody.
    fn shown(&self) -> bool {
        self.app().is_ok_and(crate::window_recovery::shown)
    }

    fn window_handle(&self) -> Option<isize> {
        #[cfg(windows)]
        {
            let window = self.app().ok()?.get_webview_window("main")?;
            window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// The core, as a command's argument.
pub struct Core(pub App);

impl<'de, R: Runtime> CommandArg<'de, R> for Core {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        Ok(Self(command.message.webview().core().clone()))
    }
}

impl Deref for Core {
    type Target = App;

    fn deref(&self) -> &App {
        &self.0
    }
}

/// The core, from the window's app, its windows and webviews.
pub trait CoreExt<R: Runtime> {
    fn core(&self) -> &App;
}

impl<R: Runtime, M: Manager<R>> CoreExt<R> for M {
    fn core(&self) -> &App {
        self.state::<App>().inner()
    }
}
