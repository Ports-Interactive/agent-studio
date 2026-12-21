//! Calls an interface sends twice. The desktop window's page posts each call to this process with
//! `fetch`, and when a fetch fails on the way, as every call in flight does when a WebView2 helper
//! process restarts, Tauri sends the same call again through `postMessage`, which the page then
//! uses until it reloads. On 2026-10-11 the second copies of two replies' `run_agent` calls, 13 and
//! 57 minutes into those replies, were refused as second replies to their conversations: both
//! replies showed as failed while their CLIs worked on (docs/DIAGNOSTICS.md). The page names every
//! call (`src/lib/window-answers.ts`), which the copy carries too, and a call that acts runs its work
//! once per name: a copy that arrives while the work runs, or after it ended, receives the same
//! answer. Any interface that may send a call again names it the same way (`Call::named`).
use super::Answer;
use crate::App;
use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// How long a finished call keeps its answer for a copy. Tauri sends the copy as soon as the
/// first try fails, so it comes at once, unless the page stalls.
const KEEP_ANSWER: Duration = Duration::from_secs(10 * 60);
/// How long a finished call is remembered at all, so that a later copy is refused rather than
/// run a second time.
const REMEMBER: Duration = Duration::from_secs(24 * 60 * 60);
/// What a copy receives when its call's answer is gone.
pub const NO_ANSWER: &str = "This request already ran, and its answer could not reach this window.";

/// A finished call's answer.
type Settled = Arc<Result<Answer, String>>;

enum Entry {
    /// Settles with the answer, or with none when the work stopped without one.
    Running(watch::Receiver<Option<Option<Settled>>>),
    Done {
        at: Instant,
        answer: Option<Settled>,
    },
}

/// The calls this app ran for its interfaces, by their names.
#[derive(Clone, Default)]
pub struct Calls(Arc<Mutex<HashMap<String, Entry>>>);

/// A name an interface gives: a UUID, or anything as short and plain.
pub fn valid(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

enum Claim {
    /// The call's first arrival, which does the work and answers its copies.
    First(Settle),
    /// A copy that arrived while the work runs.
    Waiting(watch::Receiver<Option<Option<Settled>>>),
    /// A copy that arrived after the work ended.
    Ended(Option<Settled>),
}

impl Calls {
    fn claim(&self, id: &str, now: Instant) -> Claim {
        let mut calls = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        calls.retain(|_, entry| match entry {
            Entry::Running(_) => true,
            Entry::Done { at, answer } => {
                let age = now.saturating_duration_since(*at);
                if age >= KEEP_ANSWER {
                    *answer = None;
                }
                age < REMEMBER
            }
        });
        match calls.get(id) {
            Some(Entry::Running(settled)) => Claim::Waiting(settled.clone()),
            Some(Entry::Done { answer, .. }) => Claim::Ended(answer.clone()),
            None => {
                let (sender, receiver) = watch::channel(None);
                calls.insert(id.to_owned(), Entry::Running(receiver));
                Claim::First(Settle {
                    calls: self.clone(),
                    id: id.to_owned(),
                    sender: Some(sender),
                })
            }
        }
    }

    /// Runs `work` for the call named `id` unless an earlier copy of it already did, and returns
    /// its answer. A copy waits for the work that runs, however long it takes. A panic in the work
    /// is its answer's error, which copies get too, rather than ending the app (panics.rs). A name
    /// that is no plain short name runs its work as an unnamed call does.
    pub async fn run<F>(&self, id: &str, work: F) -> Result<Answer, String>
    where
        F: Future<Output = Result<Answer, String>> + Send,
    {
        let work = crate::panics::caught(work);
        if !valid(id) {
            return work.await;
        }
        match self.claim(id, Instant::now()) {
            Claim::First(mut settle) => {
                let answer = work.await;
                settle.settle(Some(Arc::new(answer.clone())), Instant::now());
                answer
            }
            Claim::Waiting(mut settled) => {
                let answer = settled
                    .wait_for(Option::is_some)
                    .await
                    .ok()
                    .and_then(|settled| settled.clone())
                    .flatten();
                answer_of(answer)
            }
            Claim::Ended(answer) => answer_of(answer),
        }
    }
}

/// Runs `work` once for the call named `id`, with the calls this app keeps.
pub async fn run<F>(app: &App, id: &str, work: F) -> Result<Answer, String>
where
    F: Future<Output = Result<Answer, String>> + Send,
{
    match app.try_state::<Calls>() {
        Some(calls) => calls.run(id, work).await,
        None => crate::panics::caught(work).await,
    }
}

/// Records the first arrival's answer for its copies, or that it ended without one when dropped
/// unanswered.
struct Settle {
    calls: Calls,
    id: String,
    sender: Option<watch::Sender<Option<Option<Settled>>>>,
}

impl Settle {
    fn settle(&mut self, answer: Option<Settled>, at: Instant) {
        let Some(sender) = self.sender.take() else {
            return;
        };
        self.calls
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                self.id.clone(),
                Entry::Done {
                    at,
                    answer: answer.clone(),
                },
            );
        sender.send_replace(Some(answer));
    }
}

impl Drop for Settle {
    fn drop(&mut self) {
        self.settle(None, Instant::now());
    }
}

/// The answer a copy receives.
fn answer_of(answer: Option<Settled>) -> Result<Answer, String> {
    answer
        .map(|answer| (*answer).clone())
        .unwrap_or_else(|| Err(NO_ANSWER.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn text(value: &str) -> Answer {
        Answer::Json(format!("{value:?}"))
    }

    #[tokio::test]
    async fn a_call_whose_work_panics_answers_with_its_error_and_so_do_its_copies() {
        let calls = Calls::default();
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        let first = tokio::spawn({
            let calls = calls.clone();
            async move {
                calls
                    .run("p", async move {
                        let _ = released.await;
                        let answer = std::hint::black_box(None::<Answer>).expect("in the call");
                        Ok(answer)
                    })
                    .await
            }
        });
        tokio::task::yield_now().await;
        let copy = tokio::spawn({
            let calls = calls.clone();
            async move { calls.run("p", async { Ok(text("1")) }).await }
        });
        tokio::task::yield_now().await;
        release.send(()).unwrap();
        let error = first.await.unwrap().unwrap_err();
        assert!(
            error.starts_with("Agent Studio hit an internal error: in the call"),
            "{error}"
        );
        assert_eq!(copy.await.unwrap(), Err(error));
    }

    #[tokio::test]
    async fn a_copy_that_arrives_while_the_work_runs_gets_its_answer() {
        let calls = Calls::default();
        let runs = Arc::new(AtomicUsize::new(0));
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        let work = |runs: Arc<AtomicUsize>| async move {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(text("complete"))
        };
        let first = tokio::spawn({
            let (calls, runs) = (calls.clone(), runs.clone());
            async move {
                calls
                    .run("a", async move {
                        let _ = released.await;
                        work(runs).await
                    })
                    .await
            }
        });
        tokio::task::yield_now().await;
        let copy = tokio::spawn({
            let (calls, runs) = (calls.clone(), runs.clone());
            async move { calls.run("a", work(runs)).await }
        });
        tokio::task::yield_now().await;
        assert!(!copy.is_finished(), "the copy waits for the first arrival");
        release.send(()).unwrap();
        assert_eq!(first.await.unwrap(), Ok(text("complete")));
        assert_eq!(copy.await.unwrap(), Ok(text("complete")));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_copy_after_the_work_ended_gets_the_same_answer_and_errors_too() {
        let calls = Calls::default();
        let runs = AtomicUsize::new(0);
        let fail = || async {
            runs.fetch_add(1, Ordering::SeqCst);
            Err::<Answer, _>("This conversation is busy.".to_string())
        };
        assert_eq!(
            calls.run("b", fail()).await,
            Err("This conversation is busy.".into())
        );
        assert_eq!(
            calls.run("b", fail()).await,
            Err("This conversation is busy.".into())
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        // Other names, and names that are none, run their own work.
        assert!(calls.run("c", fail()).await.is_err());
        assert!(calls.run("a b", fail()).await.is_err());
        assert!(calls.run("a b", fail()).await.is_err());
        assert_eq!(runs.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn work_that_stops_unanswered_tells_its_copies() {
        let calls = Calls::default();
        let first = tokio::spawn({
            let calls = calls.clone();
            async move {
                calls
                    .run("d", std::future::pending::<Result<Answer, String>>())
                    .await
            }
        });
        tokio::task::yield_now().await;
        let copy = tokio::spawn({
            let calls = calls.clone();
            async move { calls.run("d", async { Ok(text("ran twice")) }).await }
        });
        tokio::task::yield_now().await;
        first.abort();
        assert_eq!(copy.await.unwrap(), Err(NO_ANSWER.into()));
        assert_eq!(
            calls.run("d", async { Ok(text("ran twice")) }).await,
            Err(NO_ANSWER.into())
        );
    }

    #[test]
    fn answers_are_kept_for_a_while_and_calls_for_a_day() {
        let calls = Calls::default();
        let start = Instant::now();
        let Claim::First(mut settle) = calls.claim("e", start) else {
            panic!("the first arrival runs the work");
        };
        settle.settle(Some(Arc::new(Ok(text("7")))), start);
        let Claim::Ended(answer) = calls.claim("e", start + KEEP_ANSWER / 2) else {
            panic!("a copy gets the answer");
        };
        assert_eq!(answer_of(answer), Ok(text("7")));
        let Claim::Ended(answer) = calls.claim("e", start + KEEP_ANSWER) else {
            panic!("a later copy is still refused");
        };
        assert_eq!(answer_of(answer), Err(NO_ANSWER.into()));
        assert!(matches!(
            calls.claim("e", start + REMEMBER),
            Claim::First(_)
        ));
    }

    #[test]
    fn only_plain_short_names_count() {
        assert!(valid("4f7d0c1e-2b8a-4c3e-9a51-0d6f2b7c9e10"));
        assert!(!valid(""));
        assert!(!valid(&"a".repeat(65)));
        assert!(!valid("a b"));
        assert!(!valid("a/b"));
    }
}
