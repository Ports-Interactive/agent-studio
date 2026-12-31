//! The native window as the interface the core runs in (the core's app.rs): it opens pages in the
//! browser, shows alerts and plays the chime (alerts.rs), and says whether anyone can see it. The
//! core asks from threads of its own, so what only the window's thread can do is posted to it.
use crate::{alerts, window::handle};
use agent_studio_core::app::{Alert, Interface};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui_kit::AppContext as _;
use std::sync::{
    Arc,
    atomic::{AtomicIsize, Ordering},
};

/// Shows the folder at `path` in the system's file manager.
pub fn reveal(path: &str, cx: &mut gpui_kit::App) {
    let program = match () {
        () if cfg!(windows) => "explorer.exe",
        () if cfg!(target_os = "macos") => "open",
        () => "xdg-open",
    };
    let path = std::path::PathBuf::from(path);
    // One of a WSL distribution that is stopped answers once that has started.
    let shown = cx.background_spawn(async move {
        if !path.is_dir() {
            return Err("The folder is not there.");
        }
        // It answers as it likes, and ends by itself.
        let shown = std::process::Command::new(program).arg(&path).spawn();
        shown
            .map(drop)
            .map_err(|_| "The folder could not be shown.")
    });
    cx.spawn(async move |cx| {
        if let Err(why) = shown.await {
            cx.update(|cx| crate::kit::tell(why, cx));
        }
    })
    .detach();
}

/// Something another thread, another launch or the system asks the window for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// To show in front, wherever it is: hidden in the tray, minimized or behind others.
    Show,
    /// To show what an alert named: a chat's id, or `workflow:<id>`.
    Open(String),
    /// To be built again, with everything that runs going on (window::reload).
    Reload,
    /// To end the app as closing its window did before the tray.
    Quit,
}

/// The window, as the core's interface and as other threads reach it. Cloned freely.
#[derive(Clone)]
pub struct Desktop(Arc<Shared>);

struct Shared {
    /// The window's native handle, or 0 while there is none.
    window: AtomicIsize,
    asks: UnboundedSender<Ask>,
}

impl Desktop {
    /// The interface, and what the window's thread is asked for from now on.
    pub fn new() -> (Self, UnboundedReceiver<Ask>) {
        let (asks, asked) = unbounded();
        let shared = Shared {
            window: AtomicIsize::new(0),
            asks,
        };
        (Self(Arc::new(shared)), asked)
    }

    /// The window others see from now on: 0 for none.
    pub fn attach(&self, window: isize) {
        self.0.window.store(window, Ordering::SeqCst);
    }

    /// The window's native handle, while there is one.
    pub fn window(&self) -> Option<isize> {
        Some(self.0.window.load(Ordering::SeqCst)).filter(|window| *window != 0)
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.0.asks.unbounded_send(ask);
    }

    /// Whether the window is in front and not minimized, on the desktop the keyboard and pointer
    /// use.
    pub fn in_front(&self) -> bool {
        self.window().is_some_and(handle::in_front)
    }
}

impl Interface for Desktop {
    fn open_url(&self, url: &str) -> bool {
        // As 1.x opens them, through Tauri's opener.
        open::that_detached(url).is_ok()
    }

    fn prepare_alerts(&self) -> Result<(), String> {
        alerts::prepare()
    }

    fn alert(&self, alert: &Alert) -> Result<(), String> {
        alerts::show(self, alert)
    }

    fn chime(&self) -> Result<(), String> {
        alerts::chime()
    }

    // Nothing is read for a window nobody sees.
    fn shown(&self) -> bool {
        self.window().is_some_and(handle::shown)
    }

    fn window_handle(&self) -> Option<isize> {
        self.window()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_reach_the_windows_thread_in_order() {
        let (desktop, mut asked) = Desktop::new();
        assert_eq!(desktop.window(), None);
        assert!(!desktop.shown() && !desktop.in_front());
        desktop.ask(Ask::Show);
        desktop.clone().ask(Ask::Open("workflow:1".into()));
        assert_eq!(asked.try_recv().unwrap(), Ask::Show);
        assert_eq!(asked.try_recv().unwrap(), Ask::Open("workflow:1".into()));
        desktop.attach(7);
        assert_eq!(desktop.window_handle(), Some(7));
        desktop.attach(0);
        assert_eq!(desktop.window_handle(), None);
    }
}
