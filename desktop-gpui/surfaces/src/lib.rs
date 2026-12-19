//! Web-only content inside a GPUI application. Ordinary text, code, chat controls,
//! links and navigation belong to GPUI. The embedded renderer owns a bounded slot,
//! never the surrounding application or its host connection.
#[cfg(target_family = "wasm")]
mod browser;
mod core;
#[cfg(target_os = "linux")]
mod linux;
mod request;
mod screen_values;
mod types;
#[cfg(windows)]
mod windows;

use async_channel::Receiver;
use core::{Command, Feedback};
pub use request::{Action, Operation, Request};
use serde_json::Value;
pub use types::{
    Bounds, Content, File, Group, Key, Kind, Lighting, Look, Screen, Scroll, Theme, published,
};

/// Each request or action ID belongs to one opening of one viewer. Supply its
/// result through complete. Late results after reload or close are discarded.
#[derive(Debug)]
pub enum Event {
    Ready {
        key: Key,
    },
    Focus {
        key: Key,
        focused: bool,
    },
    Views {
        key: Key,
        result: Result<Value, String>,
    },
    Failure {
        key: Option<Key>,
        message: String,
    },
    Height {
        key: Key,
        height: f64,
    },
    Scroll {
        key: Key,
        places: Vec<Scroll>,
    },
    Lighting {
        mode: Lighting,
    },
    /// Only playing sounds are protected from idle renderer eviction.
    Playback {
        key: Key,
        playing: bool,
    },
    Duration {
        key: Key,
        seconds: f64,
    },
    Expand {
        key: Key,
    },
    ReadPast {
        key: Key,
        pixels: f32,
        wheel: bool,
    },
    AdjacentGroup {
        key: Key,
        forward: bool,
    },
    Selected {
        key: Key,
        index: usize,
    },
    Close {
        key: Key,
    },
    External {
        key: Key,
        url: String,
    },
    Request(Request),
    Action {
        key: Key,
        id: u64,
        action: Action,
    },
}

/// All methods enqueue work. Await events().recv() on a GPUI task or worker
/// and route events by key. No WebView exists until content has a visible slot.
pub struct Surfaces {
    submit: Feedback,
    events: Receiver<Event>,
    #[cfg(windows)]
    worker: Option<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "linux")]
    closed: Receiver<()>,
}

impl Surfaces {
    /// The profile must already be initialized by studio-host. QA profiles cannot
    /// load published account pages or enable an external network connection.
    #[cfg(windows)]
    pub fn windows(hwnd: isize, profile: &std::path::Path) -> Result<Self, String> {
        windows::start(hwnd, profile)
    }
    /// The XID and scale are those of the GPUI client window on the
    /// default X display. The renderer opens its own connection.
    #[cfg(target_os = "linux")]
    pub fn x11(id: u32, scale: f32, profile: &std::path::Path) -> Result<Self, String> {
        linux::start(id, scale, profile)
    }

    #[cfg(target_family = "wasm")]
    pub fn browser() -> Result<Self, String> {
        browser::start()
    }

    /// Clones share one consumer queue. Reading from a clone consumes the event.
    pub fn events(&self) -> Receiver<Event> {
        self.events.clone()
    }
    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
    pub fn open(&self, key: Key, content: Content) -> Result<(), String> {
        content.validate()?;
        if key.chat.is_empty() || key.id.is_empty() {
            return Err("Missing content identity".into());
        }
        self.submit.send(Command::Open(key, Box::new(content)))
    }
    /// Render fallback pictures for a model on THIS host after a relay cache
    /// miss. Give each job a unique key. No surface placement is necessary.
    #[cfg(windows)]
    pub fn model_views(
        &self,
        key: Key,
        environment: impl Into<String>,
        args: Value,
    ) -> Result<(), String> {
        if key.chat.is_empty() || key.id.is_empty() {
            return Err("Missing model request identity".into());
        }
        let content = Content::render(environment.into(), args)?;
        self.submit.send(Command::Render(key, Box::new(content)))
    }
    pub fn place(&self, key: &Key, bounds: Bounds) {
        let _ = self.submit.send(Command::Place(key.clone(), Some(bounds)));
    }
    pub fn set_lighting(&self, mode: Lighting) -> Result<(), String> {
        self.submit.send(Command::Lighting(mode))
    }
    pub fn hide(&self, key: &Key) {
        let _ = self.submit.send(Command::Place(key.clone(), None));
    }
    pub fn reload(&self, key: &Key) {
        let _ = self.submit.send(Command::Reload(key.clone()));
    }
    pub fn close(&self, key: &Key) {
        let _ = self.submit.send(Command::Close(key.clone()));
    }
    /// Release other chats' web processes, retaining what GPUI needs to display
    /// them at the same reading position on their next placement. Saved screens
    /// stay mounted but hidden. Background model renders are unaffected.
    pub fn retain_chat(&self, chat: &str) {
        let _ = self.submit.send(Command::Retain(chat.to_string()));
    }
    pub fn remove_chat(&self, chat: &str) {
        let _ = self.submit.send(Command::Remove(chat.to_string()));
    }
    pub fn clear(&self) {
        let _ = self.submit.send(Command::Clear);
    }
    /// Enable native range streaming only for files on this exact environment.
    pub fn set_local_environment(&self, environment: Option<String>) {
        let _ = self.submit.send(Command::Local(environment));
    }
    pub fn set_look(&self, key: &Key, look: Look) -> Result<(), String> {
        if !look.valid() {
            return Err("Invalid content theme".into());
        }
        self.submit.send(Command::Look(key.clone(), look))
    }
    pub fn set_scroll(&self, key: &Key, places: Vec<Scroll>) {
        let _ = self.submit.send(Command::Scroll(key.clone(), places));
    }
    pub fn complete(&self, id: u64, result: Result<Value, String>) {
        let _ = self.submit.send(Command::Complete(id, result));
    }
    /// End X11 child use before releasing the GPUI parent. The caller
    /// awaits this off the window callback, even during shutdown.
    #[cfg(target_os = "linux")]
    pub fn release_x11(&self) -> Receiver<()> {
        let _ = self.submit.send(Command::Shutdown);
        self.closed.clone()
    }
    /// Dropping the controller also requests shutdown. A desktop caller can
    /// explicitly wait for child-window cleanup on a background thread.
    pub fn shutdown(self) {
        let _ = self.submit.send(Command::Shutdown);
        #[cfg(target_os = "linux")]
        let _ = self.closed.recv_blocking();
        #[cfg(windows)]
        {
            let mut owner = self;
            if let Some(worker) = owner.worker.take() {
                let _ = worker.join();
            }
        }
    }
}
impl Drop for Surfaces {
    fn drop(&mut self) {
        let _ = self.submit.send(Command::Shutdown);
    }
}
