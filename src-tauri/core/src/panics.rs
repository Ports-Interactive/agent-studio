//! A panic in a reply ends that reply with an error naming it, rather than the app and every
//! other chat's reply with it (requested 2026-12-17, after a panic in the turn a parked CLI began
//! by itself closed the app: "couldn't we show an error on the reply so we know it paniced?"), and
//! so does one in a window's request (asked the same day): its call answers with the error. What is
//! caught is what a reply runs itself, its turn and the work around it (`runner.rs`), what the app
//! does to send a chat's messages itself (`sends/watch.rs`), each of its syncs with the relay
//! (`relay_sync.rs`), every command's body and
//! `Call::once`'s work, and the blocking work any of these starts through
//! `spawn_blocking` here, whose handle then answers with the panic. A panic anywhere else, in the
//! work the app keeps running (the watchdog, the reservations gate, update checks, a parked CLI's
//! reader) or in a task a reply or request spawned, still ends the app as the release build did
//! before it unwound, since whatever it ended would otherwise be gone without a word. Each panic
//! leaves a `panic` report in the diagnostics (docs/standards/diagnostics.md).

use serde::Serialize;
use std::{
    any::Any,
    cell::{Cell, RefCell},
    future::Future,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context, Poll},
};

thread_local! {
    /// How many replies' work this thread runs now, each inside the one that called it.
    static CATCHING: Cell<usize> = const { Cell::new(0) };
    /// What the panic a reply's work just caught on this thread said, and where.
    static CAUGHT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Lets a panic in a reply's work end that reply and ends the app at any other, each after its
/// report in `folder`. Installed once the app has its data folder: never in tests, whose harness
/// catches their panics itself.
pub fn install(folder: PathBuf) {
    install_ending(folder, std::process::abort);
}

fn install_ending(folder: PathBuf, end: fn() -> !) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let text = describe(info);
        let caught = CATCHING.with(Cell::get) > 0;
        report(&folder, &text, !caught);
        if caught {
            CAUGHT.with(|last| *last.borrow_mut() = Some(text));
        } else {
            end();
        }
    }));
}

/// The reply's work `work`, whose panic becomes its error.
pub fn caught<F, T>(work: F) -> Caught<F>
where
    F: Future<Output = Result<T, String>>,
{
    Caught {
        work: Some(Box::pin(work)),
    }
}

/// A reply's work, whose panic becomes its error (`caught`). Boxed: the work it holds is the
/// largest part of a reply, which every future around it would otherwise move on the stack.
pub struct Caught<F> {
    work: Option<Pin<Box<F>>>,
}

impl<F, T> Future for Caught<F>
where
    F: Future<Output = Result<T, String>>,
{
    type Output = Result<T, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(work) = self.work.as_mut() else {
            return Poll::Ready(Err("Agent Studio hit an internal error.".into()));
        };
        match catching(|| work.as_mut().poll(cx)) {
            Ok(polled) => polled,
            Err(error) => {
                // What the work held, such as its CLI, is let go while panics are still caught.
                let work = self.work.take();
                let _ = catching(move || drop(work));
                Poll::Ready(Err(error))
            }
        }
    }
}

/// Runs blocking work on the app's runtime (runtime.rs), from any thread. Started by a reply's or
/// a window request's work, it is part of that work: its panic becomes the error its handle
/// answers with, which the caller already turns into its own, rather than ending the app.
pub fn spawn_blocking<F, R>(work: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let part = Part::of_caller();
    crate::runtime::spawn_blocking(move || part.run(work))
}

/// `spawn_blocking` for work started as `tokio::task::spawn_blocking` starts it.
pub fn spawn_blocking_tokio<F, R>(work: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let part = Part::of_caller();
    tokio::task::spawn_blocking(move || part.run(work))
}

/// Whether blocking work is part of the reply's or request's work that started it.
#[derive(Clone, Copy)]
struct Part(bool);

impl Part {
    fn of_caller() -> Self {
        Part(CATCHING.with(Cell::get) > 0)
    }

    fn run<R>(self, work: impl FnOnce() -> R) -> R {
        let _inside = self.0.then(Inside::enter);
        work()
    }
}

/// This thread runs part of a reply's or request's work while it lives, also while a panic
/// unwinds past it to the handle of the blocking work.
struct Inside;

impl Inside {
    fn enter() -> Self {
        CATCHING.with(|depth| depth.set(depth.get() + 1));
        Inside
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        CATCHING.with(|depth| depth.set(depth.get() - 1));
        // The handle's error carries the panic: nothing here takes what the hook kept.
        CAUGHT.with(|last| last.borrow_mut().take());
    }
}

/// Runs `work` as part of a reply's: its panic unwinds to here and becomes the reply's error.
fn catching<R>(work: impl FnOnce() -> R) -> Result<R, String> {
    CATCHING.with(|depth| depth.set(depth.get() + 1));
    let result = catch_unwind(AssertUnwindSafe(work));
    CATCHING.with(|depth| depth.set(depth.get() - 1));
    result.map_err(|payload| {
        let text = CAUGHT
            .with(|last| last.borrow_mut().take())
            .unwrap_or_else(|| payload_text(payload.as_ref()).to_owned());
        format!("Agent Studio hit an internal error: {text}")
    })
}

/// A panic's message and the place in the source it came from.
fn describe(info: &std::panic::PanicHookInfo<'_>) -> String {
    let message = payload_text(info.payload());
    match info.location() {
        Some(at) => format!("{message} ({}:{})", at.file(), at.line()),
        None => message.to_owned(),
    }
}

fn payload_text(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic without a message")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report<'a> {
    kind: &'static str,
    detected_at: String,
    version: &'static str,
    process_id: u32,
    thread: &'a str,
    panic: &'a str,
    /// The panic ended the app, rather than only the reply whose work it was.
    ended_app: bool,
}

/// What a check of an interface's sources found (`uncaught`).
#[derive(Debug, Default)]
pub struct Uncaught {
    /// How many commands the sources hold.
    pub commands: usize,
    /// Commands whose body is not caught: `file:line`.
    pub commands_uncaught: Vec<String>,
    /// Blocking work started otherwise than through `spawn_blocking` here: `file:line`.
    pub blocking: Vec<String>,
}

/// Checks the Rust sources under `source`, but the files `skipped` and tests: every command answers
/// its window with a panic's error, its body caught (`caught`), and blocking work starts through
/// `spawn_blocking` here. For the tests of this crate and of an interface's.
pub fn uncaught(source: &Path, skipped: &[&str]) -> Uncaught {
    fn files(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let mut found = vec![];
    files(source, &mut found);
    let mut checked = Uncaught::default();
    for path in found {
        let name = path.strip_prefix(source).unwrap().display().to_string();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        if skipped.contains(&file.as_str()) || file == "tests.rs" || file.ends_with("_tests.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            if line.trim_start().starts_with("#[tauri::command") {
                checked.commands += 1;
                // The body's first line, after the signature that ends with its brace.
                let body = lines[at..]
                    .iter()
                    .position(|line| line.trim_end().ends_with('{'))
                    .and_then(|open| lines.get(at + open + 1));
                if !body.is_some_and(|line| line.trim_start().starts_with("crate::panics::caught("))
                {
                    checked.commands_uncaught.push(format!("{name}:{}", at + 1));
                }
            }
            if line.contains("async_runtime::spawn_blocking(")
                || line.contains("tokio::task::spawn_blocking(")
                || line.contains("runtime::spawn_blocking(")
            {
                checked.blocking.push(format!("{name}:{}", at + 1));
            }
        }
    }
    checked
}

fn report(folder: &Path, panic: &str, ended_app: bool) {
    let at = crate::diagnostics::now_ms();
    let current = std::thread::current();
    let report = Report {
        kind: "panic",
        detected_at: crate::diagnostics::rfc3339(at),
        version: env!("CARGO_PKG_VERSION"),
        process_id: std::process::id(),
        thread: current.name().unwrap_or("unnamed"),
        panic,
        ended_app,
    };
    // A panic in the same millisecond as one before takes the next free name.
    let mut named = at;
    while folder
        .join(format!("{}-panic.json", crate::diagnostics::stamp(named)))
        .exists()
    {
        named += 1;
    }
    let _ = crate::diagnostics::save(
        folder,
        &crate::diagnostics::stamp(named),
        report.kind,
        &report,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_reply_s_work_ends_as_it_returns_and_its_panic_becomes_its_error() {
        assert_eq!(caught(async { Ok::<_, String>(7) }).await, Ok(7));
        assert_eq!(
            caught(async { Err::<u8, _>("Refused".to_string()) }).await,
            Err("Refused".into())
        );
        // Without the app's hook, the panic's own message names it.
        let ended = caught(async {
            std::hint::black_box(None::<u8>).expect("validated conversation");
            Ok::<_, String>(())
        })
        .await;
        assert_eq!(
            ended,
            Err("Agent Studio hit an internal error: validated conversation".into())
        );
        assert_eq!(CATCHING.with(Cell::get), 0);
        // A reply's work inside another's: the inner one ends with its error and the outer goes on.
        let outer = caught(async {
            let inner = caught(async {
                Ok::<u8, String>(std::hint::black_box(None::<u8>).expect("in the turn"))
            })
            .await;
            assert!(inner.unwrap_err().ends_with("in the turn"));
            Ok::<_, String>("after the turn")
        })
        .await;
        assert_eq!(outer, Ok("after the turn"));
    }

    /// Blocking work belongs to what started it, in the blocking work added later too. The
    /// desktop window's crate checks its own commands and blocking work the same way
    /// (src-tauri/src/lib.rs).
    #[test]
    fn blocking_work_starts_here() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found = uncaught(&source, &["panics.rs", "runtime.rs"]);
        assert_eq!(found.commands, 0, "commands belong to an interface's crate");
        assert!(
            found.blocking.is_empty(),
            "start blocking work with crate::panics::spawn_blocking: {:?}",
            found.blocking
        );
    }

    /// Where the app's hook runs, in a process of its own: it ends that process the test's way.
    const CHILD: &str = "AGENT_STUDIO_PANICS_TEST_FOLDER";
    const ENDED: i32 = 86;

    fn end_for_test() -> ! {
        std::process::exit(ENDED)
    }

    /// Runs the test `name` again in a process of its own, which the hook ends: what it printed,
    /// and the panic reports it left, oldest first.
    fn in_child(name: &str) -> (String, Vec<serde_json::Value>) {
        let folder = tempfile::tempdir().unwrap();
        let test = format!("panics::tests::{name}");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test, "--nocapture", "--test-threads=1"])
            .env(CHILD, folder.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(ENDED), "{stdout}\n{stderr}");
        let mut paths: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        paths.sort();
        let reports = paths
            .iter()
            .map(|path| {
                assert!(path.to_string_lossy().ends_with("-panic.json"));
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
            })
            .collect();
        (stdout, reports)
    }

    /// What the child printed after `label`: the harness writes the test's name on the same line
    /// first.
    fn printed<'a>(stdout: &'a str, label: &str) -> &'a str {
        stdout
            .lines()
            .find_map(|line| line.split_once(label).map(|(_, rest)| rest))
            .unwrap_or_else(|| panic!("nothing after {label}: {stdout}"))
    }

    #[test]
    fn a_panic_in_a_reply_or_its_blocking_work_ends_that_work_and_one_elsewhere_the_app() {
        if let Some(folder) = std::env::var_os(CHILD) {
            install_ending(PathBuf::from(folder), end_for_test);
            let runtime = tokio::runtime::Builder::new_multi_thread().build().unwrap();
            let reply = runtime.block_on(caught(async {
                std::hint::black_box(None::<u8>).expect("validated conversation");
                Ok::<_, String>(())
            }));
            // The app goes on after the reply's panic: the test reads what the reply ended with.
            println!("REPLY ENDED WITH: {}", reply.unwrap_err());
            // Blocking work a reply started is part of it: its handle answers with the panic.
            let blocking = runtime.block_on(caught(async {
                let app =
                    spawn_blocking(|| std::hint::black_box(None::<u8>).expect("in blocking work"))
                        .await;
                let tokio = spawn_blocking_tokio(|| {
                    std::hint::black_box(None::<u8>).expect("in blocking work too")
                })
                .await;
                Ok::<_, String>((app.is_err(), tokio.is_err()))
            }));
            println!("BLOCKING ENDED WITH: {blocking:?}");
            // Blocking work no reply started is not: its panic ends the app.
            let _ = runtime.block_on(async {
                spawn_blocking_tokio(|| {
                    std::hint::black_box(None::<u8>).expect("blocking work outside a reply")
                })
                .await
            });
            println!("THE APP WENT ON");
            return;
        }
        let (stdout, reports) = in_child(
            "a_panic_in_a_reply_or_its_blocking_work_ends_that_work_and_one_elsewhere_the_app",
        );
        let reply = printed(&stdout, "REPLY ENDED WITH: ");
        assert!(
            reply.starts_with("Agent Studio hit an internal error: validated conversation (")
                && reply.contains("panics.rs:"),
            "{reply}"
        );
        assert_eq!(
            printed(&stdout, "BLOCKING ENDED WITH: "),
            "Ok((true, true))"
        );
        assert!(!stdout.contains("THE APP WENT ON"), "{stdout}");
        let panics: Vec<_> = reports
            .iter()
            .map(|report| {
                assert_eq!(report["kind"], "panic");
                assert_eq!(report["processId"], reports[0]["processId"]);
                let place = report["panic"].as_str().unwrap();
                (
                    place.rsplit_once(" (").unwrap().0,
                    report["endedApp"].as_bool(),
                )
            })
            .collect();
        assert_eq!(
            panics,
            [
                ("validated conversation", Some(false)),
                ("in blocking work", Some(false)),
                ("in blocking work too", Some(false)),
                ("blocking work outside a reply", Some(true)),
            ]
        );
        assert_eq!(
            format!(
                "Agent Studio hit an internal error: {}",
                reports[0]["panic"].as_str().unwrap()
            ),
            reply
        );
    }
}
