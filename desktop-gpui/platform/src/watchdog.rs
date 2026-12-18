//! A stalled renderer, an unanswered window message and a silent host are
//! different incidents. Observe them independently without blocking the UI.
use crate::{
    settings,
    shell::{lock, Core},
    window_health::{self, Draw, Drawing, Minutes, PageSample, Sample},
    Event, PageHealth, Reason,
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
include!(concat!(env!("OUT_DIR"), "/diagnostics.rs"));

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCall {
    command: String,
    waited_ms: u64,
}
impl PendingCall {
    /// Record command names and durations only. No argument, path or response
    /// may be used as a diagnostic label.
    pub fn new(command: &str, waited: Duration) -> Result<Self, String> {
        if command.is_empty()
            || !command
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:|-".contains(&b))
        {
            return Err("Invalid diagnostic command name.".into());
        }
        Ok(Self {
            command: command.into(),
            waited_ms: millis(waited),
        })
    }
}

enum Message {
    Page(PageSample),
    Attached,
    Save(Reason),
    Calls(Duration, Vec<PendingCall>),
    Stop,
}

pub(crate) struct Health {
    send: Sender<Message>,
    receive: Mutex<Option<Receiver<Message>>>,
    chat: Mutex<Option<String>>,
}
impl Default for Health {
    fn default() -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            send,
            receive: Mutex::new(Some(receive)),
            chat: Mutex::default(),
        }
    }
}
impl Health {
    pub fn attached(&self) {
        let _ = self.send.send(Message::Attached);
    }
    pub fn stop(&self) {
        let _ = self.send.send(Message::Stop);
    }
    pub fn record(&self, reason: Reason) {
        let _ = self.send.send(Message::Save(reason));
    }
    pub fn stall(&self, after: Duration, calls: Vec<PendingCall>) {
        let _ = self.send.send(Message::Calls(after, calls));
    }
    pub fn heartbeat(&self, visible: bool, chat: Option<&str>, detail: PageHealth) {
        *lock(&self.chat) = chat.map(String::from);
        let _ = self
            .send
            .send(Message::Page(PageSample::new(visible, detail)));
    }
    pub fn chat(&self) -> Option<String> {
        lock(&self.chat).clone()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe {
    Answered,
    Blocked,
    Failed,
}
#[cfg(windows)]
fn probe(hwnd: isize) -> Probe {
    use windows_sys::Win32::{
        Foundation::{GetLastError, SetLastError, ERROR_SUCCESS, ERROR_TIMEOUT, HWND},
        UI::WindowsAndMessaging::{
            SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, WM_NULL,
        },
    };
    if !crate::windows_shell::valid(hwnd) {
        return Probe::Failed;
    }
    let mut result = 0;
    // SAFETY: a process-owned HWND receives an empty WM_NULL from the watch's
    // worker. No pointers are passed to the target thread.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        if SendMessageTimeoutW(
            hwnd as HWND,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            500,
            &mut result,
        ) != 0
        {
            Probe::Answered
        } else if matches!(GetLastError(), ERROR_SUCCESS | ERROR_TIMEOUT) {
            Probe::Blocked
        } else {
            Probe::Failed
        }
    }
}
#[cfg(not(windows))]
fn probe(_: isize) -> Probe {
    Probe::Answered
}

#[derive(Default)]
struct Tracker {
    visible: bool,
    quiet: Duration,
    blocked: Duration,
    failed: u32,
    drawing: Drawing,
}
impl Tracker {
    fn page(&mut self, page: PageSample) {
        self.visible = page.visible;
        self.quiet = Duration::ZERO;
    }

    /// One incident per outage. A window thread that cannot process messages
    /// explains a silent UI, so it takes precedence over a missing heartbeat.
    fn step(&mut self, status: Probe, took: Duration) -> Option<(&'static str, Duration)> {
        let step = awake(took);
        if status == Probe::Failed {
            self.failed = self.failed.saturating_add(1);
        } else {
            self.failed = 0;
        }
        if status == Probe::Blocked {
            self.blocked += step;
        } else {
            self.blocked = Duration::ZERO;
        }
        if self.visible && status == Probe::Answered {
            self.quiet += step;
        } else {
            self.quiet = Duration::ZERO;
        }
        if self.failed >= FAILED_POSTS {
            Some(("windowQueue", SLICE * self.failed))
        } else if self.blocked >= STALL {
            Some(("windowThread", self.blocked))
        } else if self.quiet >= SILENCE {
            Some(("windowSilent", self.quiet))
        } else {
            None
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    kind: &'static str,
    detected_at: String,
    after_ms: u64,
    version: &'static str,
    process_id: u32,
    visible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    dump: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dump_error: Option<String>,
    recovered_after_ms: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    calls: Vec<PendingCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repair: Option<&'static str>,
}

#[derive(Clone)]
struct Incident {
    directory: PathBuf,
    stamp: String,
    report: Arc<Mutex<Report>>,
}

impl Incident {
    fn begin(
        core: &Core,
        kind: &'static str,
        after: Duration,
        visible: bool,
        calls: Vec<PendingCall>,
    ) -> Option<Self> {
        let directory = settings::diagnostics(&core.root).ok()?;
        let at = now_ms();
        let repair = matches!(kind, "windowSilent" | "windowNotDrawing");
        let report = Report {
            kind,
            detected_at: rfc3339(at),
            after_ms: millis(after),
            version: env!("CARGO_PKG_VERSION"),
            process_id: std::process::id(),
            visible,
            dump: None,
            dump_error: None,
            recovered_after_ms: None,
            calls,
            repair: repair.then_some("window"),
        };
        let incident = Self {
            directory,
            stamp: stamp(at),
            report: Arc::new(Mutex::new(report)),
        };
        incident.change(|_| {});
        #[cfg(windows)]
        if !core.isolated && kind != "windowCalls" {
            let other = incident.clone();
            let root = core.root.clone();
            if thread::Builder::new()
                .name("studio-watch-report".into())
                .spawn(move || {
                    let outcome = dump(&root, &format!("{}-{kind}", other.stamp));
                    other.change(|report| match outcome {
                        Ok(name) => report.dump = Some(name),
                        Err(message) => report.dump_error = Some(message),
                    });
                })
                .is_err()
            {
                incident.change(|report| {
                    report.dump_error = Some("Cannot start the diagnostic helper.".into())
                });
            }
        }
        Some(incident)
    }
    fn change(&self, update: impl FnOnce(&mut Report)) {
        let mut report = lock(&self.report);
        update(&mut report);
        let _ = save(&self.directory, &self.stamp, report.kind, &*report);
    }
    fn recovered(self, after: Duration) {
        self.change(|report| report.recovered_after_ms = Some(millis(after)));
    }
}

#[derive(Default)]
struct Monitor {
    tracker: Tracker,
    minutes: Minutes,
    longest: Duration,
    open: Option<(&'static str, Duration, Option<Incident>)>,
    drawing: Option<Incident>,
}
impl Monitor {
    fn sample(&mut self, core: &Core, page: Option<PageSample>) {
        let (front, idle) = observation(core);
        self.minutes.add(Sample {
            at: now_ms(),
            page,
            in_front: front,
            user_idle_ms: idle.map(millis),
            window_thread_ms: millis(std::mem::take(&mut self.longest)),
        });
    }

    fn record(&mut self, core: &Core, reason: Reason) {
        self.sample(core, None);
        let at = now_ms();
        let record = window_health::Record {
            kind: "windowMinutes",
            written_at: rfc3339(at),
            reason,
            version: env!("CARGO_PKG_VERSION").into(),
            process_id: std::process::id(),
            samples: self.minutes.samples(),
        };
        let result = settings::diagnostics(&core.root)
            .and_then(|folder| write_record(&folder, &stamp(at), &record));
        if let Err(error) = result {
            core.emit(Event::Failure(error));
        }
    }

    fn tick(&mut self, core: &Core, took: Duration, status: Probe) {
        let current = self.tracker.step(status, took);
        let kind = current.map(|(kind, _)| kind);
        if let Some((previous, elapsed, report)) = self.open.take() {
            let total = elapsed + awake(took);
            if Some(previous) == kind {
                self.open = Some((previous, total, report));
            } else if let Some(report) = report {
                report.recovered(total);
            }
        }
        if let Some((kind, after)) = current.filter(|_| self.open.is_none()) {
            let report = Incident::begin(core, kind, after, self.tracker.visible, vec![]);
            self.open = Some((kind, after, report));
            if kind == "windowSilent" {
                core.reload(Reason::Reload);
            }
        }
        let now = now_ms();
        if self
            .minutes
            .last_at()
            .is_none_or(|at| now.saturating_sub(at) >= millis(window_health::QUIET))
        {
            self.sample(core, None);
        }
        let (front, idle) = observation(core);
        match self
            .tracker
            .drawing
            .step(self.minutes.current_page(now), front, idle, awake(took))
        {
            Draw::Fine => {}
            Draw::Stopped(after) => {
                self.drawing = Incident::begin(core, "windowNotDrawing", after, true, vec![]);
                core.reload(Reason::NotDrawing);
            }
            Draw::Again(after) => {
                if let Some(report) = self.drawing.take() {
                    report.recovered(after);
                }
            }
        }
    }
}

fn observation(core: &Core) -> (bool, Option<Duration>) {
    if core.isolated {
        return (false, None);
    }
    #[cfg(windows)]
    let foreground = crate::windows_shell::foreground(core.window());
    #[cfg(not(windows))]
    let foreground = false;
    (foreground, window_health::user_idle())
}

pub(crate) fn start(core: Arc<Core>) -> Result<JoinHandle<()>, String> {
    let messages = lock(&core.health.receive)
        .take()
        .ok_or("Window watch already started.")?;
    thread::Builder::new()
        .name("studio-window-watch".into())
        .spawn(move || watch(core, messages))
        .map_err(|_| "Could not start the window watch.".into())
}

fn watch(core: Arc<Core>, messages: Receiver<Message>) {
    let mut monitor = Monitor::default();
    let mut last = Instant::now();
    loop {
        let delay = SLICE.saturating_sub(last.elapsed());
        match messages.recv_timeout(delay) {
            Ok(Message::Page(page)) => {
                monitor.tracker.page(page);
                monitor.sample(&core, Some(page));
            }
            Ok(Message::Attached) => {
                monitor.tracker = Tracker::default();
                last = Instant::now();
            }
            Ok(Message::Calls(after, calls)) => {
                Incident::begin(&core, "windowCalls", after, monitor.tracker.visible, calls);
            }
            Ok(Message::Save(reason)) => monitor.record(&core, reason),
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => {
                monitor.record(&core, Reason::Quit);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if last.elapsed() < SLICE {
            continue;
        }
        let window = core.window();
        if window == 0 || core.closing() {
            last = Instant::now();
            continue;
        }
        let began = Instant::now();
        let status = probe(window);
        if core.window() != window {
            last = Instant::now();
            continue;
        }
        monitor.longest = monitor.longest.max(awake(began.elapsed()));
        let now = Instant::now();
        monitor.tick(&core, now.duration_since(last), status);
        last = now;
    }
}

#[cfg(windows)]
const DUMP: &str = "--studio-window-dump";

/// Call before creating a GPUI window. Only the app's own child can report on
/// its parent and the helper never handles a test workspace.
pub fn run_helper() -> bool {
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        if !args.next().is_some_and(|mode| mode == DUMP) {
            return false;
        }
        let (Some(root), Some(pid), Some(name), None) =
            (args.next(), args.next(), args.next(), args.next())
        else {
            std::process::exit(2);
        };
        let Ok((root, false)) = settings::profile(Path::new(&root)) else {
            std::process::exit(2);
        };
        let (Ok(pid), Ok(name)) = (pid.into_string(), name.into_string()) else {
            std::process::exit(2);
        };
        if !valid_name(&name) || !own_parent(&pid) || settings::diagnostics(&root).is_err() {
            std::process::exit(2);
        }
        std::process::exit(dump_main(&root, &[pid, name]));
    }
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
fn own_parent(pid: &str) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let Ok(pid) = pid.parse::<u32>() else {
        return false;
    };
    let own = std::process::id();
    if pid == 0 || pid == own {
        return false;
    }
    // SAFETY: only this process's parent field is consulted. The shared helper
    // also checks the exact executable before creating its own diagnostic file.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut row = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(list, &mut row);
        while found != 0 && row.th32ProcessID != own {
            found = Process32NextW(list, &mut row);
        }
        CloseHandle(list);
        found != 0 && row.th32ParentProcessID == pid
    }
}

#[cfg(windows)]
fn dump(root: &Path, name: &str) -> Result<String, String> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let exe = std::env::current_exe().map_err(|_| "Cannot locate the app.")?;
    let mut helper = Command::new(exe)
        .arg(DUMP)
        .arg(root)
        .arg(std::process::id().to_string())
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "Cannot start the diagnostic helper.")?;
    let deadline = Instant::now() + DUMP_TIME;
    loop {
        match helper.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("The diagnostic helper failed.".into()),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = helper.kill();
                let _ = helper.wait();
                return Err("The diagnostic helper did not finish.".into());
            }
        }
    }
    prune(&root.join(FOLDER), KEEP_DUMPS, |name| {
        name.ends_with(".dmp")
    });
    Ok(format!("{name}.dmp"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_report_per_outage_and_one_reload_when_the_visible_window_goes_silent() {
        use crate::{Options, Shell};
        let area = tempfile::tempdir().unwrap();
        let root = area.path();
        std::fs::write(root.join(".studio-gpui"), "agent-studio/2").unwrap();
        std::fs::write(root.join(".studio-qa"), "").unwrap();
        let shell = Shell::start(root, Options::default()).unwrap();
        let events = shell.events();
        let core = shell.core();
        #[cfg(windows)]
        {
            let window = core.worker.load(std::sync::atomic::Ordering::Acquire);
            assert!(probe(window) == Probe::Answered);
            assert!(probe(0) == Probe::Failed);
        }
        let mut monitor = Monitor::default();
        monitor
            .tracker
            .page(PageSample::new(true, PageHealth::default()));
        for _ in 0..66 {
            monitor.tick(core, SLICE, Probe::Answered);
        }
        assert_eq!(events.try_recv().unwrap(), Event::Reload);
        monitor
            .tracker
            .page(PageSample::new(true, PageHealth::default()));
        monitor.tick(core, SLICE, Probe::Answered);
        assert!(monitor.open.is_none());
        for _ in 0..12 {
            monitor.tick(core, SLICE, Probe::Blocked);
        }
        monitor.tick(core, SLICE, Probe::Answered);
        assert!(events.try_recv().is_err());
        shell.shutdown();
        let mut failures = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(root.join(FOLDER)).unwrap() {
            let path = entry.unwrap().path();
            assert_eq!(path.extension().unwrap(), "json");
            let report: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let kind = report["kind"].as_str().unwrap();
            if kind != "windowMinutes" {
                assert!(failures
                    .insert(
                        kind.to_owned(),
                        report["recoveredAfterMs"].as_u64().unwrap()
                    )
                    .is_none());
            }
        }
        assert_eq!(failures.len(), 2);
        assert_eq!(failures["windowSilent"], 67_000);
        assert_eq!(failures["windowThread"], 13_000);
    }
    #[test]
    fn thread_queue_and_ui_failures_have_distinct_thresholds_and_sleep_does_not_count() {
        let mut tracker = Tracker::default();
        for _ in 0..70 {
            assert!(tracker.step(Probe::Answered, SLICE).is_none());
        }
        tracker.page(PageSample::new(true, PageHealth::default()));
        for _ in 0..59 {
            assert!(tracker.step(Probe::Answered, SLICE).is_none());
        }
        assert!(tracker
            .step(Probe::Answered, Duration::from_secs(7200))
            .is_none());
        assert_eq!(
            tracker.step(Probe::Answered, SLICE),
            Some(("windowSilent", SILENCE))
        );
        for _ in 0..9 {
            assert!(tracker.step(Probe::Blocked, SLICE).is_none());
        }
        assert_eq!(
            tracker.step(Probe::Blocked, SLICE),
            Some(("windowThread", STALL))
        );
        assert!(tracker.step(Probe::Answered, SLICE).is_none());
        for _ in 0..2 {
            assert!(tracker.step(Probe::Failed, SLICE).is_none());
        }
        assert_eq!(
            tracker.step(Probe::Failed, SLICE),
            Some(("windowQueue", SLICE * 3))
        );
        tracker.page(PageSample::new(false, PageHealth::default()));
        for _ in 0..70 {
            assert!(tracker.step(Probe::Answered, SLICE).is_none());
        }
    }
    #[test]
    fn diagnostics_accept_command_names_without_payloads() {
        assert!(PendingCall::new("save_workspace_patch", SLICE).is_ok());
        assert!(PendingCall::new("C:/profile/path", SLICE).is_err());
        assert!(PendingCall::new("run_agent {}", SLICE).is_err());
        #[cfg(windows)]
        {
            assert!(!own_parent(&std::process::id().to_string()));
            assert!(!valid_name("../elsewhere"));
        }
    }
}
