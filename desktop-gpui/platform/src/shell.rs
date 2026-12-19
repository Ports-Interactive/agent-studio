//! The window sends requests and short observations only. Explorer, the file system,
//! the watchdog and each modal dialog run independently of the GPUI executor.
use crate::{
    dialogs, settings, watchdog, Dialog, PageHealth, PendingCall, Reason, Selection, WindowBehavior,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(windows)]
use crate::windows_shell as system;

#[cfg(test)]
mod tests;

const STOPPED: &str = "Window services are closed.";
pub(crate) const ISOLATED: &str = "Unavailable in an isolated CLI test.";

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    isolated: bool,
}
impl Options {
    /// Keep all changes in the synthetic profile. No Explorer integration, file
    /// pickers, minidumps, notifications, visible windows or OS settings.
    pub fn isolated() -> Self {
        Self { isolated: true }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    Show,
    Hidden,
    Reload,
    Quit,
    Failure(String),
}

pub(crate) type Changed = Sender<Result<WindowBehavior, String>>;
pub(crate) enum Command {
    Behavior(bool, Changed),
    Show,
    Stop,
}

struct Flags {
    behavior: WindowBehavior,
    icon: bool,
    quitting: bool,
    hidden: bool,
}

pub(crate) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Core {
    pub root: PathBuf,
    pub isolated: bool,
    flags: Mutex<Flags>,
    subscribers: Mutex<Vec<Sender<Event>>>,
    requests: Sender<Command>,
    pub worker: AtomicIsize,
    window: AtomicIsize,
    closing: AtomicBool,
    count: AtomicU32,
    #[cfg(windows)]
    overlay: Arc<crate::badges::Overlay>,
    pub health: watchdog::Health,
}

impl Core {
    fn enqueue(&self, command: Command) -> Result<(), String> {
        if self.closing.load(Ordering::Acquire) {
            return Err(STOPPED.into());
        }
        self.requests.send(command).map_err(|_| STOPPED)?;
        system::wake(self.worker.load(Ordering::Acquire))
    }

    pub fn window(&self) -> isize {
        self.window.load(Ordering::Acquire)
    }
    pub fn closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }
    pub fn emit(&self, event: Event) {
        lock(&self.subscribers).retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }

    pub fn behavior(&self) -> WindowBehavior {
        lock(&self.flags).behavior.clone()
    }

    /// Publish availability only after the icon exists. Restore any hidden window
    /// if Explorer restarts or the saved setting removes its only way back.
    pub fn icon(&self, enabled: bool, result: Result<bool, String>) {
        let reopen = {
            let mut state = lock(&self.flags);
            state.behavior.close_to_tray = enabled;
            state.icon = matches!(result, Ok(true));
            state.behavior.unavailable = result.err();
            state.hidden && !state.icon && !state.quitting
        };
        if reopen {
            self.show();
        }
    }

    pub fn show(&self) {
        if self.closing() || lock(&self.flags).quitting {
            return;
        }
        let window = self.window();
        if window != 0 && !self.isolated {
            system::show(window);
        }
        lock(&self.flags).hidden = false;
        self.emit(Event::Show);
    }

    pub fn quit(&self) {
        let first = {
            let mut state = lock(&self.flags);
            !std::mem::replace(&mut state.quitting, true)
        };
        if first {
            self.emit(Event::Quit);
        }
    }

    /// Unlike a watchdog repair, Reload window is an explicit request to
    /// get back to the window, including when it was hidden or minimized.
    #[cfg(windows)]
    pub fn reload_from_tray(&self) {
        self.show();
        self.reload(Reason::Reload);
    }

    pub fn reload(&self, reason: Reason) {
        if self.closing() || lock(&self.flags).quitting {
            return;
        }
        self.health.record(reason);
        self.emit(Event::Reload);
    }

    pub fn handle(
        &self,
        command: Command,
        icon: impl FnOnce(bool) -> Result<bool, String>,
    ) -> bool {
        match command {
            Command::Stop => return false,
            Command::Show => self.show(),
            Command::Behavior(enabled, reply) => {
                let result = settings::store(&self.root, enabled).map(|()| {
                    self.icon(enabled, icon(enabled));
                    self.behavior()
                });
                let _ = reply.send(result);
            }
        }
        true
    }

    fn stop(&self) {
        if self.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.requests.send(Command::Stop);
        let worker = self.worker.load(Ordering::Acquire);
        #[cfg(windows)]
        system::cancel_popup(worker);
        let _ = system::wake(worker);
        self.health.stop();
        lock(&self.subscribers).clear();
    }

    fn badge(&self) -> Result<(), String> {
        if self.closing() {
            return Err(STOPPED.into());
        }
        if self.isolated {
            return Err(ISOLATED.into());
        }
        #[cfg(windows)]
        if self.window() != 0 {
            if !system::valid(self.window()) {
                return Err("Application window unavailable.".into());
            }
            return self.overlay.show(self.count.load(Ordering::Acquire));
        }
        #[cfg(not(windows))]
        if self.window() != 0 {
            return Err("The taskbar badge is unavailable on this platform.".into());
        }
        Ok(())
    }
}

struct Owner {
    core: Arc<Core>,
    worker: Mutex<Option<JoinHandle<()>>>,
    monitor: Mutex<Option<JoinHandle<()>>>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.core.stop();
    }
}

/// Clonable handle to the platform services of one profile and one main window.
#[derive(Clone)]
pub struct Shell(Arc<Owner>);

impl Shell {
    /// Open beside the host after its writer lock is held. Start and shutdown
    /// can wait for workers and must run off the GPUI window thread.
    pub fn start(root: &Path, options: Options) -> Result<Self, String> {
        let (root, qa) = settings::profile(root)?;
        let flags = Flags {
            behavior: settings::load(&root),
            icon: false,
            quitting: false,
            hidden: false,
        };
        let (requests, commands) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let core = Arc::new(Core {
            root,
            isolated: qa || options.isolated,
            flags: Mutex::new(flags),
            subscribers: Mutex::default(),
            requests,
            worker: AtomicIsize::new(0),
            window: AtomicIsize::new(0),
            closing: AtomicBool::new(false),
            count: AtomicU32::new(0),
            #[cfg(windows)]
            overlay: crate::badges::Overlay::new(),
            health: watchdog::Health::default(),
        });
        let service = core.clone();
        let worker = thread::Builder::new()
            .name("studio-shell".into())
            .spawn(move || {
                system::run(service.clone(), commands, ready);
                if !service.closing() {
                    service.icon(service.behavior().close_to_tray, Err(STOPPED.into()));
                    service.emit(Event::Failure(STOPPED.into()));
                }
            })
            .map_err(|_| "Could not start window services.")?;
        started.recv().map_err(|_| STOPPED)??;
        let owner = Arc::new(Owner {
            core,
            worker: Mutex::new(Some(worker)),
            monitor: Mutex::new(None),
        });
        *lock(&owner.monitor) = Some(watchdog::start(owner.core.clone())?);
        Ok(Self(owner))
    }

    pub fn events(&self) -> Receiver<Event> {
        let (send, events) = mpsc::channel();
        let mut subscribers = lock(&self.0.core.subscribers);
        if !self.0.core.closing() {
            subscribers.push(send);
        }
        events
    }

    /// Attach the current main window's native handle after creation and on replacement.
    /// It must belong to this process. This method takes no ownership of the HWND.
    pub fn attach(&self, hwnd: isize) -> Result<(), String> {
        let core = &self.0.core;
        if core.closing() {
            return Err(STOPPED.into());
        }
        if !system::valid(hwnd) {
            return Err("Application window unavailable.".into());
        }
        core.window.store(hwnd, Ordering::Release);
        core.health.attached();
        #[cfg(windows)]
        if !core.isolated {
            core.overlay.attach(hwnd);
            if core.count.load(Ordering::Acquire) > 0 {
                core.badge()?;
            }
        }
        Ok(())
    }

    pub fn detach(&self, hwnd: isize) {
        let core = &self.0.core;
        if core
            .window
            .compare_exchange(hwnd, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            #[cfg(windows)]
            core.overlay.attach(0);
            core.health.attached();
        }
    }

    pub fn window_behavior(&self) -> WindowBehavior {
        self.0.core.behavior()
    }
    pub fn set_close_to_tray(&self, enabled: bool) -> Receiver<Result<WindowBehavior, String>> {
        let (send, answer) = mpsc::channel();
        if let Err(error) = self
            .0
            .core
            .enqueue(Command::Behavior(enabled, send.clone()))
        {
            let _ = send.send(Err(error));
        }
        answer
    }

    /// Return this from GPUI's close callback. Only an installed, reachable
    /// tray icon can turn a close into a hide.
    pub fn request_close(&self) -> bool {
        let core = &self.0.core;
        let hide = {
            let mut state = lock(&core.flags);
            let hide = !core.closing()
                && !core.isolated
                && state.behavior.hides_on_close(state.icon, state.quitting);
            if hide {
                state.hidden = true;
            }
            hide
        };
        if !hide {
            return true;
        }
        if !system::hide(core.window()) {
            lock(&core.flags).hidden = false;
            return true;
        }
        self.finish_hide();
        false
    }

    fn finish_hide(&self) {
        let core = &self.0.core;
        let state = lock(&core.flags);
        // A tray click, second launch or Explorer restart can arrive
        // between the decision to hide and the actual Win32 request.
        // Send the visibility change with the same ordering as Show.
        if state.quitting || core.closing() {
            return;
        }
        if state.icon && state.hidden {
            core.emit(Event::Hidden);
        } else {
            drop(state);
            self.show();
        }
    }

    pub fn show(&self) {
        let core = &self.0.core;
        if core.enqueue(Command::Show).is_err() && !core.closing() {
            core.show();
        }
    }
    pub fn quit(&self) {
        self.0.core.quit();
    }
    /// Reset the one-shot tray Quit when persistence aborts closing. A
    /// hidden window must become reachable to show why the save failed.
    pub fn cancel_quit(&self) {
        let reveal = {
            let mut state = lock(&self.0.core.flags);
            std::mem::take(&mut state.quitting) && state.hidden
        };
        if reveal {
            self.show();
        }
    }
    pub fn reload(&self) {
        self.0.core.reload(Reason::Shortcut);
    }
    pub fn set_badge(&self, count: u32) -> Result<(), String> {
        self.0.core.count.store(count, Ordering::Release);
        self.0.core.badge()
    }

    pub fn heartbeat(&self, visible: bool, chat: Option<&str>) {
        self.heartbeat_with(visible, chat, PageHealth::default());
    }
    pub fn heartbeat_with(&self, visible: bool, chat: Option<&str>, health: PageHealth) {
        self.0.core.health.heartbeat(visible, chat, health);
    }
    pub fn open_chat(&self) -> Option<String> {
        self.0.core.health.chat()
    }
    pub fn record_stall(&self, after: Duration, waiting: Vec<PendingCall>) {
        self.0.core.health.stall(after, waiting);
    }
    pub fn record_minutes(&self, reason: Reason) {
        self.0.core.health.record(reason);
    }
    pub fn dialog(&self, dialog: Dialog) -> Selection {
        let core = &self.0.core;
        dialogs::start(core.window(), core.isolated || core.closing(), dialog)
    }
    pub fn pick_files(&self) -> Selection {
        self.dialog(Dialog::files())
    }
    pub fn pick_folder(&self) -> Selection {
        self.dialog(Dialog::folder())
    }
    pub fn save_file(&self, suggested: &str) -> Selection {
        self.dialog(Dialog::save(suggested))
    }
    pub fn shutdown(&self) {
        self.0.core.stop();
        for worker in [&self.0.worker, &self.0.monitor] {
            let mut join = lock(worker);
            if let Some(worker) = join.take() {
                let _ = worker.join();
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn core(&self) -> &Core {
        &self.0.core
    }
}

/// A second start requests the existing profile's window, without opening another
/// writer or sending the path through a public IPC endpoint.
pub fn activate_existing(root: &Path) -> bool {
    settings::profile(root).is_ok_and(|(root, _)| system::activate(&root))
}

#[cfg(not(windows))]
mod system {
    use super::*;
    pub fn valid(hwnd: isize) -> bool {
        hwnd != 0
    }
    pub fn show(_: isize) {}
    pub fn hide(_: isize) -> bool {
        false
    }
    pub fn activate(_: &Path) -> bool {
        false
    }
    pub fn wake(_: isize) -> Result<(), String> {
        Ok(())
    }
    pub fn run(core: Arc<Core>, commands: Receiver<Command>, ready: Sender<Result<(), String>>) {
        let icon = |_: bool| Err("A tray icon is unavailable on this platform.".into());
        core.icon(core.behavior().close_to_tray, icon(true));
        if ready.send(Ok(())).is_err() {
            return;
        }
        for command in commands {
            if !core.handle(command, icon) {
                break;
            }
        }
    }
}
