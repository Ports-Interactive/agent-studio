//! What is asked of the chats' worktrees, one thing of each at a time: to have it there for a reply, to make
//! it for a window that asks for one, to remove it. Whatever is asked next finds it as the one before left it,
//! and goes on though nobody waits for it: a reply that is stopped leaves the worktree that is being made to
//! the chat's next one. Git that never ends, as at a filter that hangs, holds the turn: the messages of that
//! chat wait until git or the app ends, while Stop ends the reply alone and the other chats go on.
//!
//! A chat shows as soon as it is sent, before its worktree is there, which its first reply has made
//! (`chats::restore`), once, however many ask for it. Whatever reads its folder meanwhile waits for that
//! (`ready`).
use super::Place;
use crate::folders::ChatLocation;
use futures_util::future::{BoxFuture, FutureExt, Shared};
use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};
use tokio::{
    sync::{oneshot, Notify},
    task::JoinHandle,
};

/// How often a read of a folder that is yet to be there looks whether it is being made, and how long until
/// it goes on without.
const LOOKS: (Duration, u32) = (Duration::from_millis(100), 30);

const ENDED: &str = "Git stopped unexpectedly.";

/// What became of a making, for everyone who waits for it.
pub(super) type Made = Shared<BoxFuture<'static, Result<(), String>>>;

struct Making {
    /// Which of the things asked of the worktree it is.
    asked: u64,
    environment_id: String,
    place: Place,
    root: String,
    made: Made,
}

/// What goes on with one worktree.
#[derive(Default)]
struct Own {
    /// How many things were asked of it, since the first that is not over.
    asked: u64,
    /// The end of the last of them, which the next waits for.
    last: Option<Shared<oneshot::Receiver<()>>>,
    /// The last making among them.
    making: Option<Making>,
}

impl Own {
    /// The making that is the last thing asked of it.
    fn makes(&self) -> Option<&Making> {
        self.making.as_ref().filter(|it| it.asked == self.asked)
    }
}

#[derive(Default)]
struct All {
    /// The worktrees something goes on with, by the files of their records.
    own: HashMap<PathBuf, Own>,
    /// Where replies work.
    held: Vec<Held>,
    /// Told as it is known of one where it does.
    found: Arc<Notify>,
    /// The worktrees chats have by turns that somebody takes or removes just now, by their environments.
    claimed: Vec<(String, String)>,
}

/// Where a reply works.
struct Held {
    environment_id: String,
    place: Place,
    /// The worktree its folder is in by its name.
    named: Option<String>,
    /// Those of others it is in by whatever links are on the way. None until that was looked at: it may be any.
    found: Option<Vec<String>>,
    own: Weak<()>,
}

impl Held {
    fn is_named(&self, root: &str) -> bool {
        let named = self.named.as_ref();
        named.is_some_and(|named| self.place.is_same(named, root))
    }
}

impl All {
    fn replies(&self) -> impl Iterator<Item = &Held> {
        self.held.iter().filter(|own| own.own.strong_count() > 0)
    }

    /// Whether a reply works in the worktree at `root`, or may, but for the one of the chat whose own folder is `mine`.
    fn is_held(&self, environment_id: &str, root: &str, mine: Option<&str>) -> bool {
        self.replies().any(|own| {
            let is_there = |at: &String| own.place.is_same(at, root);
            let is_found = || {
                let found = own.found.as_ref();
                found.is_none_or(|found| found.iter().any(is_there))
            };
            own.environment_id == environment_id
                && !mine.is_some_and(|mine| own.is_named(mine))
                && (own.is_named(root) || is_found())
        })
    }
}

/// What goes on with the chats' worktrees.
#[derive(Clone, Default)]
pub struct Makings(Arc<Mutex<All>>);

/// Nobody else takes or removes a worktree chats have by turns while this is held (slots.rs).
pub(super) struct Claim(Makings, (String, String));

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.lock().claimed.retain(|own| *own != self.1);
    }
}

/// A reply works in a worktree for as long as this is held.
pub struct Hold(Arc<()>);

impl Hold {
    /// Which one it is, for whoever finds out where that reply works.
    pub(super) fn weak(&self) -> Weak<()> {
        Arc::downgrade(&self.0)
    }
}

impl Makings {
    /// The app's own.
    pub(super) fn of(app: &crate::App) -> Self {
        let own = app.try_state::<Self>();
        own.map(|own| own.inner().clone()).unwrap_or_default()
    }

    fn lock(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work` while no other worktree is recorded.
    pub(super) fn alone<T>(&self, work: impl FnOnce() -> T) -> T {
        let _all = self.lock();
        work()
    }

    /// Claims the worktree `choose` names by its environment and folder, which is told of each whether it is
    /// claimed or a reply works in it, or may, also one whose chat was not saved yet. No other is chosen or recorded
    /// meanwhile.
    pub(super) fn claims<T>(
        &self,
        choose: impl FnOnce(&dyn Fn(&str, &str) -> bool) -> Option<((String, String), T)>,
    ) -> Option<(Claim, T)> {
        self.claims_for(None, choose)
    }

    /// The same for the chat whose own folder is `mine`, whose reply waits for that.
    pub(super) fn claims_for<T>(
        &self,
        mine: Option<&str>,
        choose: impl FnOnce(&dyn Fn(&str, &str) -> bool) -> Option<((String, String), T)>,
    ) -> Option<(Claim, T)> {
        let mut all = self.lock();
        let is_claimed = |environment: &str, root: &str| {
            let mut claimed = all.claimed.iter();
            claimed.any(|(of, own)| of == environment && own == root)
                || all.is_held(environment, root, mine)
        };
        let (own, chosen) = choose(&is_claimed)?;
        all.claimed.push(own.clone());
        Some((Claim(self.clone(), own), chosen))
    }

    /// Settles something about the worktrees at `roots` in a moment in which nobody else comes to them: not where a reply
    /// works in one by then, or may, but for that of the chat whose own folder is `mine`.
    pub(super) fn settles<T>(
        &self,
        environment_id: &str,
        (roots, mine): (&[&str], Option<&str>),
        work: impl FnOnce() -> T,
    ) -> Option<T> {
        let all = self.lock();
        let is_held = |root: &&str| all.is_held(environment_id, root, mine);
        (!roots.iter().any(is_held)).then(work)
    }

    /// Has the worktree at `named` be one a reply works in, and any other until it is known where its folder leads.
    pub(super) fn hold(&self, environment_id: &str, place: Place, named: Option<String>) -> Hold {
        let own = Arc::new(());
        let mut all = self.lock();
        all.held.retain(|own| own.own.strong_count() > 0);
        all.held.push(Held {
            environment_id: environment_id.into(),
            place,
            named,
            found: None,
            own: Arc::downgrade(&own),
        });
        Hold(own)
    }

    /// The folder of the reply that has `hold` leads to the worktrees at `roots`, and to no others.
    pub(super) fn found(&self, hold: &Weak<()>, roots: Vec<String>) {
        let mut all = self.lock();
        let mut held = all.held.iter_mut();
        if let Some(own) = held.find(|own| own.own.ptr_eq(hold)) {
            own.found = Some(roots);
        }
        all.found.notify_waiters();
    }

    /// Waits until it is known of each reply of an environment where it works, as it is a moment after that began, and no
    /// longer than `most`: but for that of the chat whose own folder is `mine`.
    pub(super) async fn knows(&self, environment_id: &str, mine: Option<&str>, most: Duration) {
        let found = self.lock().found.clone();
        let waits = async {
            loop {
                let told = found.notified();
                tokio::pin!(told);
                told.as_mut().enable();
                let is_open = |own: &Held| {
                    let is_mine = mine.is_some_and(|mine| own.is_named(mine));
                    own.environment_id == environment_id && own.found.is_none() && !is_mine
                };
                if !self.lock().replies().any(is_open) {
                    return;
                }
                told.await;
            }
        };
        let _ = tokio::time::timeout(most, waits).await;
    }

    /// Whether no reply works in the worktree at `root`, or none does any more after one of these waits.
    pub(super) async fn is_left(&self, environment_id: &str, root: &str, waits: &[u64]) -> bool {
        for wait in waits {
            tokio::time::sleep(Duration::from_secs(*wait)).await;
            if !self.is_held(environment_id, root) {
                return true;
            }
        }
        false
    }

    /// Whether a reply works in the worktree at `root`, or may.
    pub(super) fn is_held(&self, environment_id: &str, root: &str) -> bool {
        self.lock().is_held(environment_id, root, None)
    }

    /// Has `work` go on with the worktree `file` records once all that was asked of it before is over.
    fn next<T: Send + 'static>(
        &self,
        all: &mut All,
        file: &Path,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> JoinHandle<Result<T, String>> {
        let own = all.own.entry(file.to_owned()).or_default();
        let (ends, ended) = oneshot::channel();
        let before = own.last.replace(ended.shared());
        own.asked += 1;
        let (makings, key, asked) = (self.clone(), file.to_owned(), own.asked);
        crate::runtime::spawn(async move {
            if let Some(before) = before {
                let _ = before.await;
            }
            let done = crate::panics::caught(work).await;
            let mut all = makings.lock();
            // Whoever hears that it failed and asks again has it done anew.
            if let Some(own) = all.own.get_mut(&key) {
                own.making.take_if(|making| making.asked == asked);
                if own.asked == asked {
                    all.own.remove(&key);
                }
            }
            drop(ends);
            done
        })
    }

    /// Has `work` go on with the worktree `file` records, in its turn, as to remove it.
    pub(super) async fn turn<T: Send + 'static>(
        &self,
        file: &Path,
        work: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Result<T, String> {
        let done = {
            let mut all = self.lock();
            self.next(&mut all, file, work)
        };
        done.await.unwrap_or_else(|_| Err(ENDED.into()))
    }

    /// Has `work` see to it that the worktree at `root`, which `file` records, is there, in its turn. It is
    /// on its way as this answers. Where that is what was asked of it last, whoever asks waits for the same.
    pub(super) fn make(
        &self,
        file: &Path,
        (environment_id, place, root): (&str, Place, &str),
        work: impl Future<Output = Result<(), String>> + Send + 'static,
    ) -> Made {
        let mut all = self.lock();
        if let Some(making) = all.own.get(file).and_then(Own::makes) {
            return making.made.clone();
        }
        let done = self.next(&mut all, file, work);
        let made = async move { done.await.unwrap_or_else(|_| Err(ENDED.into())) };
        let made = made.boxed().shared();
        if let Some(own) = all.own.get_mut(file) {
            own.making = Some(Making {
                asked: own.asked,
                environment_id: environment_id.to_owned(),
                place,
                root: root.to_owned(),
                made: made.clone(),
            });
        }
        made
    }

    /// Whether the worktree `file` records, which is not there, is to come: replies wait for it and nothing
    /// else is asked of it since, or nothing goes on with it and it was `making` when that ended.
    pub(super) fn is_to_come(&self, file: &Path, making: bool) -> bool {
        let all = self.lock();
        let own = all.own.get(file);
        own.map_or(making, |own| own.makes().is_some())
    }

    /// Whether the worktree `file` records is being removed, or made for a window that may call that off: what
    /// becomes of it is not known yet.
    pub(super) fn is_busy(&self, file: &Path) -> bool {
        let all = self.lock();
        let own = all.own.get(file);
        own.is_some_and(|own| own.makes().is_none())
    }

    /// Has the worktree at `root` be the only one a reply works in.
    #[cfg(test)]
    pub(super) fn works_in(&self, environment_id: &str, root: &str) -> Hold {
        let hold = self.hold(environment_id, Place::Here, Some(root.into()));
        self.found(&hold.weak(), Vec::new());
        hold
    }

    /// Whether the worktree `file` records is being made.
    #[cfg(test)]
    pub(super) fn is_making(&self, file: &Path) -> bool {
        let all = self.lock();
        all.own.get(file).is_some_and(|own| own.making.is_some())
    }

    /// Waits until the folder `path` is there, where it lies in a worktree that is being made, and answers
    /// what became of that.
    async fn ready(&self, environment_id: &str, path: &str) -> Option<Result<(), String>> {
        let made = {
            let all = self.lock();
            let mut makings = all.own.values().filter_map(|own| own.making.as_ref());
            let is_its = |own: &&Making| {
                own.environment_id == environment_id && own.place.inside(path, &own.root)
            };
            makings.find(is_its).map(|own| own.made.clone())
        };
        Some(made?.await)
    }
}

/// Waits until the folder `path` is there, where it lies in a worktree this computer is making: what
/// reads a chat's folder asks first, since the chat is there before that. Whoever reads a folder that could
/// not be made hears so from reading it.
pub async fn ready(app: &crate::App, environment_id: &str, path: &str) {
    let makings = Makings::of(app);
    for _ in 0..LOOKS.1 {
        if makings.ready(environment_id, path).await.is_some() {
            return;
        }
        if !super::chats::is_to_come(app, environment_id, path).await {
            break;
        }
        tokio::time::sleep(LOOKS.0).await;
    }
    // It may have begun since the last look.
    makings.ready(environment_id, path).await;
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
        // Nothing holds back what lies elsewhere, or has the same path in another environment.
        let elsewhere = format!("{ROOT}-2");
        assert_eq!(makings.ready("e", &elsewhere).await, None);
        assert_eq!(makings.ready("other", &within("app")).await, None);
        let reads = makings.clone();
        let mut reads = std::pin::pin!(async move { reads.ready("e", &within("app")).await });
        assert!((&mut reads).now_or_never().is_none());

        // Everyone hears the same end, and one that failed is made anew when asked again.
        ends.send(()).unwrap();
        let failed = Err("No room.".to_owned());
        assert_eq!(
            (first.await, second.await),
            (failed.clone(), failed.clone())
        );
        assert_eq!(reads.await, Some(failed));
        assert_eq!(begun.load(Ordering::SeqCst), 1);
        assert!(makings.lock().own.is_empty());
        assert_eq!(makings.make(file, of(), work(None, Ok(()))).await, Ok(()));
        assert_eq!(begun.load(Ordering::SeqCst), 2);
        assert_eq!(makings.ready("e", &within("app")).await, None);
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

    /// What is asked of one worktree goes in the order it was asked in, and of another beside it.
    #[tokio::test]
    async fn one_thing_of_a_worktree_goes_on_at_a_time() {
        let makings = Makings::default();
        let (file, other) = (Path::new("one.json"), Path::new("other.json"));
        let told = Arc::new(Mutex::new(Vec::new()));
        let says = |what: &'static str, waits: Option<oneshot::Receiver<()>>| {
            let told = told.clone();
            async move {
                told.lock().unwrap().push(what);
                if let Some(waits) = waits {
                    let _ = waits.await;
                }
                tokio::task::yield_now().await;
                told.lock().unwrap().push(what);
                Ok(())
            }
        };
        let of = || ("e", Place::Here, ROOT);
        let (ends, ended) = oneshot::channel::<()>();
        let made = makings.make(file, of(), says("made", Some(ended)));
        let removed = makings.turn(file, says("removed", None));
        let mut removed = std::pin::pin!(removed);
        assert!((&mut removed).now_or_never().is_none());
        // It is still being made, for whoever reads its folder.
        assert!(makings.ready("e", ROOT).now_or_never().is_none());
        assert!(makings.is_busy(file) && !makings.is_to_come(file, true));
        // Asked for after it was to go, it is made after that, once for all who ask.
        let again = makings.make(file, of(), says("again", None));
        let once = makings.make(file, of(), says("never", None));
        assert!(!makings.is_busy(file) && makings.is_to_come(file, false));
        makings.turn(other, says("other", None)).await.unwrap();
        ends.send(()).unwrap();
        assert_eq!((again.await, once.await), (Ok(()), Ok(())));
        assert_eq!((made.await, removed.await), (Ok(()), Ok(())));
        assert!(!makings.is_busy(file) && !makings.is_to_come(file, false));
        let told = std::mem::take(&mut *told.lock().unwrap());
        let of_one: Vec<_> = told.into_iter().filter(|what| *what != "other").collect();
        assert_eq!(
            of_one,
            ["made", "made", "removed", "removed", "again", "again"]
        );
        assert!(makings.lock().own.is_empty());
    }

    #[test]
    fn a_reply_holds_the_folder_it_works_in_until_it_ends() {
        let makings = Makings::default();
        let hold = || makings.works_in("e", ROOT);
        let (one, other) = (hold(), hold());
        assert!(!makings.is_held("other", ROOT) && !makings.is_held("e", &within("app")));
        drop(one);
        assert!(makings.is_held("e", ROOT));
        drop(other);
        assert!(!makings.is_held("e", ROOT));
        drop(hold());
        assert_eq!(makings.lock().held.len(), 1, "what is over is forgotten");
    }

    /// Its folder can lead there by a link, which takes a moment to find out.
    #[tokio::test]
    async fn a_reply_may_work_in_any_worktree_until_it_is_known_where_it_does() {
        let makings = Makings::default();
        let settles = |root: &str, mine: Option<&str>| {
            let of = (&["elsewhere", root][..], mine);
            makings.settles("e", of, || ()).is_some()
        };
        let known = async |most: u64| {
            let begun = std::time::Instant::now();
            makings.knows("e", None, Duration::from_millis(most)).await;
            begun.elapsed() < Duration::from_millis(most)
        };
        let hold = makings.hold("e", Place::Here, Some("own".into()));
        assert!(makings.is_held("e", ROOT) && !makings.is_held("other", ROOT));
        assert!(!settles(ROOT, None) && !settles("another", None) && !known(50).await);
        // It is in nobody's way as it waits for a worktree of its own chat.
        assert!(settles(ROOT, Some("own")) && !settles(ROOT, Some("another")));
        let waits = makings.knows("e", Some("own"), Duration::from_secs(60));
        assert!(waits.now_or_never().is_some());
        let (is_known, ()) = tokio::join!(known(60_000), async {
            tokio::task::yield_now().await;
            makings.found(&hold.weak(), vec![ROOT.into()]);
        });
        assert!(is_known);
        assert!(!settles(ROOT, None) && !settles("own", None) && settles("another", None));
        makings.found(&hold.weak(), Vec::new());
        assert!(settles(ROOT, None) && !settles("own", None) && known(60_000).await);
    }
}
