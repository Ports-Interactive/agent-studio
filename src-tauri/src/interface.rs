//! The desktop window as the core's interface (core/src/app.rs): what the core tells it reaches
//! the page as Tauri events, pages open in the browser through Tauri's opener, and alerts are the
//! system's own (alerts.rs). Commands take the core as their `Core` argument, and the window's own
//! modules reach it with `CoreExt::core`.
use agent_studio_core::app::{Alert, App, Interface};
use serde_json::value::RawValue;
use std::{
    ops::Deref,
    sync::{Arc, OnceLock},
};
use tauri::{
    ipc::{CommandArg, CommandItem, InvokeError},
    AppHandle, Emitter, Manager, Runtime,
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
    fn emit(&self, event: &str, payload: &RawValue) -> Result<(), String> {
        // Nothing listens before the window is built.
        let Ok(app) = self.app() else {
            return Ok(());
        };
        app.emit(event, payload).map_err(|error| error.to_string())
    }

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
