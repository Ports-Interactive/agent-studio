//! The chats' worktrees that are being made. A chat shows as soon as it is sent, before its worktree is
//! there, which its first reply has made (`chats::restore`), and whatever reads its folder meanwhile waits
//! for that (`ready`). Each is made once, however many wait for it, and goes on though nobody does: a
//! reply that is stopped leaves it to the chat's next one.
use super::Place;
use crate::folders::ChatLocation;
use futures_util::future::{BoxFuture, FutureExt, Shared};
use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How often a read of a folder that is yet to be there looks whether it is being made, and how long until
/// it goes on without.
const LOOKS: (Duration, u32) = (Duration::from_millis(100), 30);

/// What became of one, for everyone who waits for it.
pub(super) type Made = Shared<BoxFuture<'static, Result<(), String>>>;

struct Making {
    environment_id: String,
    place: Place,
    root: String,
    made: Made,
}

/// Those under way, by the files of their records.
#[derive(Clone, Default)]
pub struct Makings(Arc<Mutex<HashMap<PathBuf, Making>>>);

impl Makings {
    /// The app's own.
    pub(super) fn of(app: &crate::App) -> Self {
        let own = app.try_state::<Self>();
        own.map(|own| own.inner().clone()).unwrap_or_default()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Making>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has `work` make the worktree at `root`, which `file` records, unless it is being made already.
    pub(super) fn make(
        &self,
        file: &Path,
        (environment_id, place, root): (&str, Place, &str),
        work: impl Future<Output = Result<(), String>> + Send + 'static,
    ) -> Made {
        let mut all = self.lock();
        if let Some(own) = all.get(file) {
            return own.made.clone();
        }
        // Another chat's, whose id begins alike, and its message as well.
        let is_there = |own: &Making| {
            let is_same = own.place.inside(root, &own.root) && own.place.inside(&own.root, root);
            own.environment_id == environment_id && is_same
        };
        if all.values().any(is_there) {
            let taken = Err(format!("{root} is another chat's."));
            return futures_util::future::ready(taken).boxed().shared();
        }
        let (makings, key) = (self.clone(), file.to_owned());
        let task = crate::runtime::spawn(async move {
            let made = crate::panics::caught(work).await;
            // Whoever hears that it failed and asks again has it made anew.
            makings.lock().remove(&key);
            made
        });
        let made = async move {
            task.await
                .unwrap_or_else(|_| Err("Git stopped unexpectedly.".into()))
        };
        let made = made.boxed().shared();
        let own = Making {
            environment_id: environment_id.to_owned(),
            place,
            root: root.to_owned(),
            made: made.clone(),
        };
        all.insert(file.to_owned(), own);
        made
    }

    /// The one `file` records, while it is being made.
    pub(super) fn under_way(&self, file: &Path) -> Option<Made> {
        self.lock().get(file).map(|own| own.made.clone())
    }

    /// Waits until the folder `path` is there, where it lies in a worktree that is being made. Answers
    /// whether it does.
    async fn ready(&self, environment_id: &str, path: &str) -> bool {
        self.first(environment_id, |own| own.place.inside(path, &own.root))
            .await
    }

    /// Waits until the worktree that is `called` so is there, where it is being made.
    pub(super) async fn called(&self, environment_id: &str, called: &str) {
        let is_it = |own: &Making| own.root.rsplit(['/', '\\']).next() == Some(called);
        self.first(environment_id, is_it).await;
    }

    /// Waits for the first of an environment that is the one, and answers whether there was any.
    async fn first(&self, environment_id: &str, is_it: impl Fn(&Making) -> bool) -> bool {
        let made = {
            let all = self.lock();
            let mut all = all
                .values()
                .filter(|own| own.environment_id == environment_id);
            all.find(|own| is_it(own)).map(|own| own.made.clone())
        };
        let Some(made) = made else {
            return false;
        };
        // Whoever reads a folder that could not be made hears so from reading it.
        let _ = made.await;
        true
    }
}

/// Waits until the folder `path` is there, where it lies in a worktree this computer is making: what
/// reads a chat's folder asks first, since the chat is there before that.
pub async fn ready(app: &crate::App, environment_id: &str, path: &str) {
    let makings = Makings::of(app);
    for _ in 0..LOOKS.1 {
        if makings.ready(environment_id, path).await {
            return;
        }
        if !super::chats::is_to_come(app, environment_id, path).await {
            // It is there, or it began between the two looks.
            makings.ready(environment_id, path).await;
            return;
        }
        tokio::time::sleep(LOOKS.0).await;
    }
}

/// The same of the folder a chat works in, for a chat that has one.
pub async fn ready_at(app: &crate::App, location: Option<&ChatLocation>) {
    if let Some(location) = location {
        ready(app, &location.environment_id, &location.path).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::oneshot;

    const ROOT: &str = if cfg!(windows) {
        r"C:\trees\fix"
    } else {
        "/trees/fix"
    };

    fn within(rest: &str) -> String {
        Place::Here.join(ROOT, rest)
    }

    #[tokio::test]
    async fn a_worktree_is_made_once_and_whoever_reads_its_folder_waits() {
        let makings = Makings::default();
        let file = Path::new("one.json");
        let begun = Arc::new(AtomicUsize::new(0));
        let (ends, ended) = oneshot::channel::<()>();
        let work = |ended: Option<oneshot::Receiver<()>>, result: Result<(), String>| {
            let begun = begun.clone();
            async move {
                begun.fetch_add(1, Ordering::SeqCst);
                if let Some(ended) = ended {
                    let _ = ended.await;
                }
                result
            }
        };
        let of = || ("e", Place::Here, ROOT);
        let first = makings.make(file, of(), work(Some(ended), Err("No room.".into())));
        let second = makings.make(file, of(), work(None, Ok(())));
        assert!(makings.under_way(file).is_some());
        assert!(makings.under_way(Path::new("other.json")).is_none());
        // Nothing holds back what lies elsewhere, or has the same path in another environment.
        makings.ready("e", &format!("{ROOT}-2")).await;
        makings.ready("other", &within("app")).await;
        makings.called("e", "app").await;
        // And nobody else makes another there meanwhile.
        let other = makings.make(Path::new("other.json"), of(), work(None, Ok(())));
        assert_eq!(other.await, Err(format!("{ROOT} is another chat's.")));
        let elsewhere = ("other", Place::Here, ROOT);
        let elsewhere = makings.make(Path::new("elsewhere.json"), elsewhere, work(None, Ok(())));
        assert_eq!(elsewhere.await, Ok(()));
        let named = makings.clone();
        let mut named = std::pin::pin!(async move { named.called("e", "fix").await });
        assert!((&mut named).now_or_never().is_none());
        let reads = makings.clone();
        let mut reads = std::pin::pin!(async move { reads.ready("e", &within("app")).await });
        assert!((&mut reads).now_or_never().is_none());

        // Everyone hears the same end, and one that failed is made anew when asked again.
        ends.send(()).unwrap();
        assert_eq!(first.await, Err("No room.".into()));
        assert_eq!(second.await, Err("No room.".into()));
        reads.await;
        named.await;
        assert_eq!(
            begun.load(Ordering::SeqCst),
            2,
            "the first and the one elsewhere"
        );
        assert!(makings.under_way(file).is_none());
        assert_eq!(makings.make(file, of(), work(None, Ok(()))).await, Ok(()));
        assert_eq!(begun.load(Ordering::SeqCst), 3);
        makings.ready("e", &within("app")).await;
    }

    /// Nobody waits for it: it goes on all the same.
    #[tokio::test]
    async fn one_nobody_waits_for_is_made_all_the_same() {
        let makings = Makings::default();
        let (tells, told) = oneshot::channel::<()>();
        let work = async move {
            let _ = tells.send(());
            Ok(())
        };
        drop(makings.make(Path::new("one.json"), ("e", Place::Here, ROOT), work));
        told.await.unwrap();
    }
}
