//! Keeps a record on this computer of what goes wrong with the window, in app data `diagnostics/`
//! as 1.x does (src-tauri/src/watchdog.rs, docs/standards/diagnostics.md), so a freeze can be
//! traced to what held it. A thread checks every second that the window's thread, GPUI's, runs a
//! task posted to it: one that leaves it waiting for ten, counting only time the computer was
//! awake, gets a report and a minidump saved by a helper process, and the report then records when
//! the freeze ended. Every five seconds the window says how it fares (health.rs), and one that
//! draws nothing for a minute while in front and in use gets a report and is built again.
//! Allocations that waited for memory are reported once they got it (the core's memory.rs). Nothing
//! here leaves this computer: not the workspace, sync, exports or prompts.
pub mod dump;

use crate::{
    active,
    desktop::{Ask, Desktop},
    health::{self, CHECK_IN, Draw, Drawing, Minutes, Reason, Said, Sample},
    identity::VERSION,
};
use agent_studio_core::{
    diagnostics::{FOLDER, millis, now_ms, rfc3339, save, stamp},
    memory,
};
use futures::{StreamExt, channel::mpsc as posts};
use gpui_kit::App;
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long the window's thread may leave a posted task waiting.
const STALL: Duration = Duration::from_secs(10);
/// One wait of the watch. One that took far longer means the computer slept, which counts for
/// nothing.
const SLICE: Duration = Duration::from_secs(1);
const ASLEEP: Duration = Duration::from_secs(5);

/// The watch over the window, which runs until the app ends. Cloned freely.
#[derive(Clone)]
pub struct Watchdog(Arc<Shared>);

struct Shared {
    desktop: Desktop,
    /// Where the reports go: app data `diagnostics/`.
    folder: PathBuf,
    /// The app is ending, when the window's thread stops taking tasks on purpose.
    ending: AtomicBool,
    minutes: Mutex<Minutes>,
    /// The longest the window's thread took to run a task since the last sample, in milliseconds.
    slowest: AtomicU64,
    /// The app's quit wrote its record: closing takes two turns when work is released first.
    quit_kept: AtomicBool,
}

/// A task for the window's thread: it answers what the window says of itself, when asked.
struct Post {
    /// Whether the window should say how it fares, and ask for its next frame.
    check: bool,
    answer: mpsc::Sender<Option<Said>>,
}

impl Watchdog {
    /// Starts the watch over the window `desktop` names. `say` answers, on the window's thread, how
    /// it fares, and asks for a frame.
    pub fn start(
        desktop: &Desktop,
        data: &std::path::Path,
        mut say: impl FnMut(&mut App) -> Option<Said> + 'static,
        cx: &mut App,
    ) -> Self {
        let (post, mut posted) = posts::unbounded::<Post>();
        cx.spawn(async move |cx| {
            while let Some(task) = posted.next().await {
                let said = task.check.then(|| cx.update(&mut say)).flatten();
                let _ = task.answer.send(said);
            }
        })
        .detach();
        let watchdog = Self::over(desktop, data);
        let watch = watchdog.clone();
        let _ = std::thread::Builder::new()
            .name("watchdog".into())
            .spawn(move || watch.watch(&post));
        watchdog
    }

    fn over(desktop: &Desktop, data: &std::path::Path) -> Self {
        Self(Arc::new(Shared {
            desktop: desktop.clone(),
            folder: data.join(FOLDER),
            ending: AtomicBool::new(false),
            minutes: Mutex::default(),
            slowest: AtomicU64::new(0),
            quit_kept: AtomicBool::new(false),
        }))
    }

    /// Ends the watch as the app ends.
    pub fn stop(&self) {
        self.0.ending.store(true, Ordering::SeqCst);
    }

    fn ending(&self) -> bool {
        self.0.ending.load(Ordering::SeqCst)
    }

    fn minutes(&self) -> MutexGuard<'_, Minutes> {
        self.0
            .minutes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes the window's last minutes, as the app quits and whenever the window is built again.
    pub fn keep_minutes(&self, reason: Reason) {
        if reason == Reason::Quit && self.0.quit_kept.swap(true, Ordering::SeqCst) {
            return;
        }
        // The moment itself, whatever the window said last.
        self.sample(None);
        let at = now_ms();
        let record = health::Record {
            kind: "windowMinutes",
            written_at: rfc3339(at),
            reason,
            version: VERSION.into(),
            process_id: std::process::id(),
            samples: self.minutes().samples(),
        };
        let _ = record.write(&self.0.folder, at);
    }

    /// Adds a moment to the window's record: what it said, if its thread answered, with what the
    /// watch sees itself.
    fn sample(&self, said: Option<Said>) {
        let sample = Sample {
            at: now_ms(),
            window: said,
            in_front: self.0.desktop.in_front(),
            user_idle_ms: active::user_idle().map(millis),
            window_thread_ms: self.0.slowest.swap(0, Ordering::SeqCst),
        };
        self.minutes().add(sample);
    }

    fn watch(&self, post: &posts::UnboundedSender<Post>) {
        let mut drawing = Drawing::default();
        let mut stopped: Option<Report> = None;
        let mut checked = Instant::now();
        let mut last = Instant::now();
        while !self.ending() {
            self.report_memory();
            let (answer, answered) = mpsc::channel();
            let check = checked.elapsed() >= CHECK_IN;
            if post.unbounded_send(Post { check, answer }).is_err() {
                return;
            }
            let Some((said, waited, freeze)) = self.wait(&answered) else {
                return;
            };
            self.0.slowest.fetch_max(millis(waited), Ordering::SeqCst);
            if check {
                checked = Instant::now();
                self.sample(said);
            }
            let took = std::mem::replace(&mut last, Instant::now()).elapsed();
            if let Some(freeze) = freeze {
                freeze.recovered(waited);
            } else {
                let said = self.minutes().said(now_ms());
                let front = self.0.desktop.in_front();
                match drawing.step(said, front, active::user_idle(), awake(took)) {
                    Draw::Fine => {}
                    Draw::Stopped(after) => {
                        let report = self.report("windowNotDrawing", after);
                        let _ = report.write();
                        stopped = Some(report);
                        self.keep_minutes(Reason::NotDrawing);
                        self.0.desktop.ask(Ask::Reload);
                    }
                    Draw::Again(after) => {
                        if let Some(report) = stopped.take() {
                            report.recovered(after);
                        }
                    }
                }
            }
            std::thread::sleep(SLICE);
        }
    }

    /// Waits for the window's thread to run a task: what it answered, how long it took and the
    /// report of the freeze it was in. None once it has ended.
    fn wait(
        &self,
        answered: &mpsc::Receiver<Option<Said>>,
    ) -> Option<(Option<Said>, Duration, Option<Report>)> {
        let mut waited = Duration::ZERO;
        let mut freeze = None;
        loop {
            let slice = Instant::now();
            let answer = answered.recv_timeout(SLICE);
            waited += awake(slice.elapsed());
            match answer {
                Ok(said) => return Some((said, waited, freeze)),
                // The task was dropped unrun: the window's thread has ended.
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if freeze.is_none() && waited >= STALL && !self.ending() {
                let started = Instant::now();
                freeze = Some(self.frozen(waited));
                // Saving the dump took a while of the stall.
                waited += started.elapsed();
            }
        }
    }

    /// Writes a report of a freeze and a minidump of this process, to complete when it ends.
    fn frozen(&self, after: Duration) -> Report {
        let mut report = self.report("windowThread", after);
        // The report first, in case saving the dump is what fails to finish.
        let _ = report.write();
        let name = format!("{}-{}", report.stamp, report.kind);
        match dump::dump(&self.0.folder, &name) {
            Ok(name) => report.dump = Some(name),
            Err(error) => report.dump_error = Some(error),
        }
        let _ = report.write();
        report
    }

    /// Writes a `memoryWait` report of the allocations that waited for memory since the last one.
    fn report_memory(&self) {
        let Some(waits) = memory::take_waits() else {
            return;
        };
        let mut report = self.report("memoryWait", Duration::from_millis(waits.longest_ms));
        report.memory = Some(MemoryWaits {
            waits: waits.waits,
            refused: waits.refused,
            largest_bytes: waits.largest_bytes,
            committed_bytes: waits.commit.committed,
            commit_limit_bytes: waits.commit.limit,
        });
        let _ = report.write();
    }

    fn report(&self, kind: &'static str, after: Duration) -> Report {
        let at = now_ms();
        Report {
            folder: self.0.folder.clone(),
            stamp: stamp(at),
            kind,
            detected_at: rfc3339(at),
            after_ms: millis(after),
            version: VERSION,
            process_id: std::process::id(),
            visible: self
                .0
                .desktop
                .window()
                .is_some_and(crate::window::handle::shown),
            dump: None,
            dump_error: None,
            recovered_after_ms: None,
            memory: None,
        }
    }
}

/// Time a wait took, unless the computer slept through it.
fn awake(took: Duration) -> Duration {
    if took > ASLEEP { Duration::ZERO } else { took }
}

/// A report as 1.x writes it, `<stamp>-<kind>.json`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    #[serde(skip)]
    folder: PathBuf,
    #[serde(skip)]
    stamp: String,
    /// `windowThread`, `windowNotDrawing` or `memoryWait`.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    memory: Option<MemoryWaits>,
}

/// Allocations Windows refused that waited for memory (the core's memory.rs).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryWaits {
    waits: u64,
    /// Waits that ended still refused, after a minute.
    refused: u64,
    largest_bytes: u64,
    /// What Windows had promised, and could promise, when the latest wait began.
    committed_bytes: u64,
    commit_limit_bytes: u64,
}

impl Report {
    fn write(&self) -> Result<(), String> {
        save(&self.folder, &self.stamp, self.kind, self)
    }

    fn recovered(mut self, after: Duration) {
        self.recovered_after_ms = Some(millis(after));
        let _ = self.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn reports(folder: &std::path::Path, kind: &str) -> Vec<Value> {
        let entries = std::fs::read_dir(folder.join(FOLDER));
        entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(kind))
            .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "json"))
            .map(|entry| serde_json::from_slice(&std::fs::read(entry.path()).unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn a_window_thread_that_answers_leaves_no_report() {
        let data = tempfile::tempdir().unwrap();
        let (desktop, _asked) = Desktop::new();
        let watchdog = Watchdog::over(&desktop, data.path());
        let (answer, answered) = mpsc::channel();
        answer.send(None).unwrap();
        let (said, waited, freeze) = watchdog.wait(&answered).unwrap();
        assert!(said.is_none() && freeze.is_none() && waited < STALL);
        // A thread that ended took its tasks with it.
        drop(answer);
        assert!(watchdog.wait(&answered).is_none());
        assert!(reports(data.path(), "windowThread").is_empty());
    }

    /// Ten real seconds, so only when asked for: `cargo test --lib -- --ignored a_frozen`.
    #[test]
    #[ignore = "waits for a freeze of eleven seconds"]
    fn a_frozen_window_thread_is_reported_with_a_dump_and_its_end() {
        let data = tempfile::tempdir().unwrap();
        let (desktop, _asked) = Desktop::new();
        let watchdog = Watchdog::over(&desktop, data.path());
        std::fs::create_dir_all(data.path().join(FOLDER)).unwrap();
        let (answer, answered) = mpsc::channel();
        std::thread::spawn(move || {
            std::thread::sleep(STALL + SLICE);
            let _ = answer.send(None);
        });
        let (_, waited, freeze) = watchdog.wait(&answered).unwrap();
        freeze.expect("the freeze is reported").recovered(waited);
        let written = reports(data.path(), "windowThread");
        assert_eq!(written.len(), 1);
        assert!(written[0]["afterMs"].as_u64().unwrap() >= 10_000);
        assert!(written[0]["recoveredAfterMs"].as_u64().unwrap() >= 11_000);
    }

    #[test]
    fn the_quits_record_is_written_once() {
        let data = tempfile::tempdir().unwrap();
        let (desktop, _asked) = Desktop::new();
        let watchdog = Watchdog::over(&desktop, data.path());
        watchdog.sample(Some(Said::default()));
        watchdog.keep_minutes(Reason::Quit);
        watchdog.keep_minutes(Reason::Quit);
        let written = reports(data.path(), "windowMinutes");
        assert_eq!(written.len(), 1);
        assert_eq!(written[0]["reason"], "quit");
        assert_eq!(written[0]["samples"].as_array().unwrap().len(), 2);
    }
}
