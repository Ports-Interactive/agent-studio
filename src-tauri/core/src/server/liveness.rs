//! A server whose runtime stops taking work, which would leave every chat and request it runs for
//! the other devices waiting: as the window's watchdog ended a server whose page or window thread
//! stopped for five minutes (src-tauri/src/watchdog.rs), this ends one whose runtime runs no task for
//! five minutes the computer was awake, for its service to start it again.
use std::{
    io::Write,
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

/// How long the runtime may take no task.
const STOPPED: Duration = Duration::from_secs(300);
/// The exit code of a server that ended for that, as the window's watchdog's.
pub(super) const RESTART: i32 = 75;
/// One wait of the watch. One that took far longer means the computer slept, which counts for
/// nothing.
const SLICE: Duration = Duration::from_secs(1);
const ASLEEP: Duration = Duration::from_secs(5);

/// Time a wait took, unless the computer slept through it.
fn awake(took: Duration) -> Duration {
    if took > ASLEEP {
        Duration::ZERO
    } else {
        took
    }
}

/// Watches the app's runtime from a thread of its own, for the app's life.
pub(super) fn watch() {
    let _ = std::thread::Builder::new()
        .name("server-liveness".into())
        .spawn(|| {
            if let Some(waited) = stops(crate::runtime::handle(), STOPPED) {
                let _ = writeln!(
                    std::io::stderr(),
                    "Agent Studio's runtime took no work for {} seconds; it ends for its service to start it again.",
                    waited.as_secs()
                );
                std::process::exit(RESTART);
            }
        });
}

/// Posts a task to `runtime` each second, and answers once one waited `limit` of awake time, or
/// never: none when the runtime went away.
fn stops(runtime: &tokio::runtime::Handle, limit: Duration) -> Option<Duration> {
    loop {
        let (answer, answered) = mpsc::channel();
        runtime.spawn(async move {
            let _ = answer.send(());
        });
        let mut waited = Duration::ZERO;
        loop {
            let slice = Instant::now();
            match answered.recv_timeout(SLICE) {
                Ok(()) => break,
                // The task was dropped unrun: the runtime has ended.
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
            waited += awake(slice.elapsed());
            if waited >= limit {
                return Some(waited);
            }
        }
        std::thread::sleep(SLICE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_that_runs_no_task_is_found_stopped() {
        // One worker, held by a task that blocks it, runs nothing else.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .unwrap();
        let (release, held) = mpsc::channel::<()>();
        runtime.spawn(async move {
            let _ = held.recv();
        });
        std::thread::sleep(Duration::from_millis(100));
        let waited = stops(runtime.handle(), Duration::from_secs(2)).unwrap();
        assert!(waited >= Duration::from_secs(2));
        release.send(()).unwrap();
        drop(runtime);
    }

    #[test]
    fn a_sleep_of_the_computer_counts_for_nothing() {
        assert_eq!(awake(Duration::from_secs(6)), Duration::ZERO);
        assert_eq!(awake(Duration::from_secs(1)), Duration::from_secs(1));
    }
}
