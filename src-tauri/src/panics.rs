//! A panic in a reply ends that reply with an error naming it, rather than the app and every
//! other chat's reply with it (requested 2026-12-17, after a panic in the turn a parked CLI began
//! by itself closed the app: "couldn't we show an error on the reply so we know it paniced?").
//! Only what a reply runs itself is caught: its turn, and the work around it (`runner.rs`). A panic
//! anywhere else, such as sync, the watchdog or a task a reply spawned, still ends the app as the
//! release build did before it unwound, since whatever it ended would otherwise be gone without a
//! word. Each panic leaves a `panic` report in the diagnostics (docs/DIAGNOSTICS.md).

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

fn report(folder: &Path, panic: &str, ended_app: bool) {
    let at = crate::watchdog::now_ms();
    let current = std::thread::current();
    let report = Report {
        kind: "panic",
        detected_at: crate::watchdog::rfc3339(at),
        version: env!("CARGO_PKG_VERSION"),
        process_id: std::process::id(),
        thread: current.name().unwrap_or("unnamed"),
        panic,
        ended_app,
    };
    // A panic in the same millisecond as one before takes the next free name.
    let mut named = at;
    while folder
        .join(format!("{}-panic.json", crate::watchdog::stamp(named)))
        .exists()
    {
        named += 1;
    }
    let _ = crate::watchdog::save(folder, &crate::watchdog::stamp(named), report.kind, &report);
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

    /// Where the app's hook runs, in a process of its own: it ends that process the test's way.
    const CHILD: &str = "AGENT_STUDIO_PANICS_TEST_FOLDER";
    const ENDED: i32 = 86;

    fn end_for_test() -> ! {
        std::process::exit(ENDED)
    }

    #[test]
    fn a_panic_in_a_reply_ends_the_reply_and_one_elsewhere_the_app_each_after_its_report() {
        if let Some(folder) = std::env::var_os(CHILD) {
            install_ending(PathBuf::from(folder), end_for_test);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let reply = runtime.block_on(caught(async {
                std::hint::black_box(None::<u8>).expect("validated conversation");
                Ok::<_, String>(())
            }));
            // The app goes on after the reply's panic: the test reads what the reply ended with.
            println!("REPLY ENDED WITH: {}", reply.unwrap_err());
            panic!("outside a reply");
        }
        let folder = tempfile::tempdir().unwrap();
        let name = "panics::tests::a_panic_in_a_reply_ends_the_reply_and_one_elsewhere_the_app_each_after_its_report";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .env(CHILD, folder.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(ENDED), "{stdout}\n{stderr}");
        // The harness writes the test's name on the same line first.
        let line = stdout
            .lines()
            .find_map(|line| {
                line.split_once("REPLY ENDED WITH: ")
                    .map(|(_, ended)| ended)
            })
            .unwrap_or_else(|| panic!("the reply never ended: {stdout}\n{stderr}"));
        assert!(
            line.starts_with("Agent Studio hit an internal error: validated conversation (src")
                && line.contains("panics.rs:"),
            "{line}"
        );
        let mut reports: Vec<serde_json::Value> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                assert!(entry.file_name().to_string_lossy().ends_with("-panic.json"));
                serde_json::from_slice(&std::fs::read(entry.path()).unwrap()).unwrap()
            })
            .collect();
        reports.sort_by_key(|report| report["endedApp"].as_bool());
        assert_eq!(reports.len(), 2, "{reports:?}");
        assert_eq!(reports[0]["kind"], "panic");
        assert_eq!(reports[0]["endedApp"], false);
        assert_eq!(
            format!(
                "Agent Studio hit an internal error: {}",
                reports[0]["panic"].as_str().unwrap()
            ),
            line
        );
        assert_eq!(reports[1]["endedApp"], true);
        assert!(reports[1]["panic"]
            .as_str()
            .unwrap()
            .starts_with("outside a reply (src"));
        assert_eq!(reports[1]["processId"], reports[0]["processId"]);
    }
}
