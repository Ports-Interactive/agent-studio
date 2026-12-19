//! The runtime the app's async work runs on, started at its first use, as Tauri's was. The desktop
//! window's crate hands it to Tauri before Tauri starts (src-tauri/src/lib.rs), so its commands and
//! the core's work share one runtime, as they did when the core spawned on Tauri's.
use std::{future::Future, sync::OnceLock};
use tokio::{
    runtime::{Handle, Runtime},
    task::JoinHandle,
};

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// The app's runtime.
pub fn handle() -> &'static Handle {
    RUNTIME
        .get_or_init(|| Runtime::new().expect("the app's async runtime could not start"))
        .handle()
}

/// Runs `future` on the app's runtime, from any thread.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    handle().spawn(future)
}

/// Runs blocking `work` on the app's runtime, from any thread. Work a reply or a request runs
/// starts it through `crate::panics::spawn_blocking`, which keeps its panic that work's.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    handle().spawn_blocking(work)
}

#[cfg(test)]
mod tests {
    #[test]
    fn runs_work_from_threads_outside_any_runtime() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            super::spawn(async move { sender.send(7).unwrap() });
        })
        .join()
        .unwrap();
        assert_eq!(receiver.recv().unwrap(), 7);
        let blocking = super::handle().block_on(super::spawn_blocking(|| 8));
        assert_eq!(blocking.unwrap(), 8);
    }
}
