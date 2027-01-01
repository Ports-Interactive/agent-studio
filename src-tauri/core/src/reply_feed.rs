//! What a reply reports to its window, kept so that a window that reloads takes the reply up again
//! (requested 2026-10-19, after a reload of the window stopped three running replies: every page
//! load ended them). A page load only detaches each reply from the document that started it: the
//! reply runs on and keeps what it reports, each event in the place its first report took and at
//! its latest report, and the reloaded window follows it with `follow_run`, which replays those
//! events, forwards the rest as they come and answers with the reply's end.
//!
//! Each event takes the next number of its reply, and what a window receives says the number of
//! the newest event it then holds (requested 2026-12-19, after a Codex reply showed the same two
//! running rows for 13 hours while it made 20,079 more calls). A window whose events stopped
//! arriving while its reply is ahead follows it again from that number (`src/lib/reply-feed.ts`),
//! so a message that never reached it costs a moment rather than the rest of the reply: Tauri's
//! channel delivers its messages in order and waits for good for one that never comes.
//!
//! Every interface the app serves follows a reply on its own (docs/decisions/one-core.md):
//! each under the id it listens to the app with (app.rs), so two follow the same reply at once,
//! and a reload of one, or a follower that replaces its own, leaves the other's as it was.
use crate::protocol::RunEvent;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::watch;

/// What a window receives of a reply in one message: events in the order the reply reported
/// them, and the number of the reply's newest event it holds once it applied them.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub events: Vec<RunEvent>,
    pub seq: u64,
}

/// How a reply's events reach the window following it.
pub type Window = Arc<dyn Fn(Delivery) -> Result<(), String> + Send + Sync>;

/// How they reach the request of another device that asked for the reply (devices/jobs.rs).
pub type Heard = Arc<dyn Fn(&RunEvent) + Send + Sync>;

/// The interface that follows a reply: the id it listens to the app under (app.rs).
pub type Follower = u64;

/// How many events a window that follows a reply again receives in one message. Each message is
/// a script posted to the window thread, and Windows keeps at most 10,000 posted messages for a
/// thread (`USERPostMessageLimit`): replaying 14,708 events one by one ran past it on 2026-12-19,
/// the post that failed had taken its place in the channel's order already, and the window waited
/// for it from then on while every later event piled up in its memory.
const REPLAY_BATCH: usize = 256;
/// A reply's end, as `run_agent` answers it.
pub type End = Result<String, String>;

/// How long a reply's events stay after its end reached the window that started it, for a reload
/// that comes before that window saved the end. A page whose calls stopped arriving took ends it
/// could not save, and its window is built again only once its silence has been found and the
/// repair has had its turn (the desktop window's watchdog.rs and window_recovery.rs), which this
/// outlasts.
pub const KEPT_AFTER_END: Duration = Duration::from_secs(300);

/// The replies this app runs, by run.
#[derive(Default)]
pub struct Feeds(Mutex<HashMap<String, Arc<Feed>>>);

/// A reply a window may follow, as `live_runs` lists it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRun {
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// Another device asked for the reply through the relay.
    pub job: bool,
    /// The reply ended while no window followed it.
    pub ended: bool,
    /// The turn of its chat's parked CLI the reply took over, begun by itself for another
    /// session's message or for its background work's report, which the window adds to the chat
    /// before following it (peer_replies.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peer: Option<crate::peer_replies::PeerTurn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<crate::peer_replies::ReportTurn>,
    /// The number of the newest event the reply reported, which a window that holds less and
    /// hears nothing follows it again from.
    pub seq: u64,
}

pub struct Feed {
    run_id: String,
    conversation: Option<String>,
    job: bool,
    /// The request of the device that asked for it, where the app answers that itself.
    heard: Option<Heard>,
    begun: Option<crate::peer_replies::Begun>,
    state: Mutex<State>,
    end: watch::Sender<Option<End>>,
    /// The reply's record in its chat, which each event goes into before it goes to a window
    /// (reply_record.rs), so no window holds more of the reply than the app.
    record: std::sync::OnceLock<Arc<crate::reply_record::Record>>,
    /// What the app does as the reply takes over the process of one that waited for background work:
    /// its message joins the chat then (sends.rs).
    joins: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

#[derive(Default)]
struct State {
    /// Each event at its latest report, with that report's number.
    events: Vec<(u64, RunEvent)>,
    /// Where each event that a later report replaces took its place.
    places: HashMap<String, usize>,
    /// The interfaces following the reply, each with how its events reach it.
    followers: Vec<(Follower, Window)>,
    /// The number of the newest event: each event the reply reports takes the next one.
    seq: u64,
}

/// Where an event goes among those a reply reported.
enum Place {
    /// A later report of the same thing replaces it where its first report was.
    Kept(String),
    /// Each report is kept: records that keep their own revisions.
    Added,
    /// Never replayed: a question's draft shows only while it is written, and a skills change is
    /// a signal of its moment.
    Dropped,
}

fn place(event: &RunEvent) -> Place {
    Place::Kept(match event {
        RunEvent::Text { .. } => "text".into(),
        RunEvent::Tool { tool } => format!("tool:{}", tool.id),
        RunEvent::Progress { id, .. } | RunEvent::Interim { id, .. } => format!("progress:{id}"),
        RunEvent::Reasoning { id, .. } => format!("reasoning:{id}"),
        RunEvent::Activity { text } => format!("activity:{text}"),
        RunEvent::Usage { .. } => "usage".into(),
        RunEvent::TimeSpent { .. } => "timespent".into(),
        RunEvent::Memory { .. } => "memory".into(),
        RunEvent::AccountUsage { .. } => "accountusage".into(),
        RunEvent::FileChanges { .. } => "filechanges".into(),
        RunEvent::Plan { .. } => "plan".into(),
        RunEvent::NativeWorkflow { .. } => "nativeworkflow".into(),
        RunEvent::BackgroundWait { .. } => "backgroundwait".into(),
        RunEvent::Awaits { .. } => "awaits".into(),
        RunEvent::UsageLimit { .. } => "usagelimit".into(),
        RunEvent::Rerouted { .. } => "rerouted".into(),
        RunEvent::Goal { .. } => "goal".into(),
        RunEvent::TakeOver => "takeover".into(),
        RunEvent::Question { question, .. } => format!("question:{}", question.id),
        RunEvent::Elicitation { elicitation } => format!("elicitation:{}", elicitation.id),
        RunEvent::Compaction { compaction } => format!("compaction:{}", compaction.id),
        RunEvent::ProposedPlan { proposed_plan } => format!("proposedplan:{}", proposed_plan.id),
        RunEvent::Steering { steering, .. } => format!("steering:{}", steering.id),
        RunEvent::PublishedArtifact {
            published_artifact, ..
        } => format!("publishedartifact:{}", published_artifact.id),
        RunEvent::Visualization { .. }
        | RunEvent::Artifact { .. }
        | RunEvent::SentFiles { .. }
        | RunEvent::Screen { .. } => return Place::Added,
        RunEvent::QuestionDraft { .. } | RunEvent::SkillsChanged => return Place::Dropped,
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Feeds {
    /// Starts keeping what the reply `run_id` reports, for `window`, the window of the interface
    /// `follower` that started it.
    pub fn open(
        &self,
        run_id: &str,
        conversation: Option<String>,
        job: bool,
        follower: Follower,
        window: Window,
    ) -> Arc<Feed> {
        let feed = Arc::new(Feed {
            run_id: run_id.into(),
            conversation,
            job,
            heard: None,
            begun: None,
            state: Mutex::new(State {
                followers: vec![(follower, window)],
                ..State::default()
            }),
            end: watch::Sender::new(None),
            record: std::sync::OnceLock::new(),
            joins: Mutex::default(),
        });
        lock(&self.0).insert(run_id.into(), feed.clone());
        feed
    }

    /// Starts keeping what the reply `run_id` reports, which the app sent itself (sends.rs): a window
    /// follows it once it holds the chat's message and its reply.
    pub fn open_sent(&self, run_id: &str, conversation: String) -> Arc<Feed> {
        let feed = Self::unfollowed(run_id, Some(conversation), None, None);
        self.list(&feed);
        feed
    }

    /// Starts keeping what the reply `run_id` reports, which another device asked for: its request
    /// hears each event, and a window follows the reply once it holds the chat with it.
    pub fn open_heard(
        &self,
        run_id: &str,
        conversation: Option<String>,
        heard: Heard,
    ) -> Arc<Feed> {
        let feed = Self::unfollowed(run_id, conversation, None, Some(heard));
        self.list(&feed);
        feed
    }

    /// Starts keeping what the reply `run_id` reports before any window follows it: a reply
    /// that took over a turn its chat's parked CLI began by itself for what `begun` names, which
    /// the window adds to the chat and follows as it hears of it (peer_replies.rs). None finds it before
    /// it is listed (`list`), once the chat is about to take it in.
    pub fn open_unfollowed(
        &self,
        run_id: &str,
        conversation: String,
        begun: crate::peer_replies::Begun,
    ) -> Arc<Feed> {
        Self::unfollowed(run_id, Some(conversation), Some(begun), None)
    }

    /// Has windows find the reply of `feed`.
    pub fn list(&self, feed: &Arc<Feed>) {
        lock(&self.0).insert(feed.run_id.clone(), feed.clone());
    }

    fn unfollowed(
        run_id: &str,
        conversation: Option<String>,
        begun: Option<crate::peer_replies::Begun>,
        heard: Option<Heard>,
    ) -> Arc<Feed> {
        Arc::new(Feed {
            run_id: run_id.into(),
            conversation,
            job: heard.is_some(),
            heard,
            begun,
            state: Mutex::default(),
            end: watch::Sender::new(None),
            record: std::sync::OnceLock::new(),
            joins: Mutex::default(),
        })
    }

    /// The interface `follower` reloaded: its new document cannot receive what the old one
    /// followed, so each reply keeps its events until the new one follows it. Other interfaces
    /// follow on.
    pub fn detach(&self, follower: Follower) {
        for feed in lock(&self.0).values() {
            lock(&feed.state)
                .followers
                .retain(|(following, _)| *following != follower);
        }
    }

    /// The replies a window may follow: those running, and those that ended while no window
    /// followed them.
    pub fn live(&self) -> Vec<LiveRun> {
        let mut live: Vec<_> = lock(&self.0)
            .values()
            .map(|feed| LiveRun {
                run_id: feed.run_id.clone(),
                conversation_id: feed.conversation.clone(),
                job: feed.job,
                ended: feed.end.borrow().is_some(),
                peer: feed.begun.as_ref().and_then(|b| b.peer()).cloned(),
                report: feed.begun.as_ref().and_then(|b| b.report()).cloned(),
                seq: lock(&feed.state).seq,
            })
            .collect();
        live.sort_by(|a, b| a.run_id.cmp(&b.run_id));
        live
    }

    pub fn get(&self, run_id: &str) -> Option<Arc<Feed>> {
        lock(&self.0).get(run_id).cloned()
    }

    /// Forgets a reply that never began, which no window follows.
    pub fn forget(&self, feed: &Arc<Feed>) {
        self.remove(feed);
    }

    fn remove(&self, feed: &Arc<Feed>) {
        let mut feeds = lock(&self.0);
        if feeds
            .get(&feed.run_id)
            .is_some_and(|kept| Arc::ptr_eq(kept, feed))
        {
            feeds.remove(&feed.run_id);
        }
    }

    /// Forgets a reply once `window`, which followed it for `follower`, has its end. A window
    /// that reloaded meanwhile, or that its interface replaced since, leaves it for the window that
    /// follows now. Another interface that follows it has its end as well, from its own call.
    pub fn release(&self, feed: &Arc<Feed>, follower: Follower, window: &Window) {
        let current = lock(&feed.state)
            .followers
            .iter()
            .any(|(following, kept)| *following == follower && Arc::ptr_eq(kept, window));
        if current {
            self.remove(feed);
        }
    }

    /// The reply ended with `end`. A window following it has its end through its own call, so
    /// its events stay only a while, for a reload before that window saved the end; a reply
    /// no window follows keeps them until one does, unless the app saved it in its chat itself
    /// (reply_record.rs), which every window that opens later reads, or another device asked for
    /// it: without a window, as on a server, every reply would otherwise be kept for good. Called
    /// from the reply's own task.
    pub fn finish(self: &Arc<Self>, feed: &Arc<Feed>, end: End) {
        feed.end.send_replace(Some(end));
        let recorded = feed.record.get().is_some() || feed.heard.is_some();
        if !recorded && lock(&feed.state).followers.is_empty() {
            return;
        }
        let (feeds, feed) = (self.clone(), feed.clone());
        tokio::spawn(async move {
            tokio::time::sleep(KEPT_AFTER_END).await;
            if recorded || !lock(&feed.state).followers.is_empty() {
                feeds.remove(&feed);
            }
        });
    }
}

impl Feed {
    /// Records what the reply reports in its chat from now on.
    pub fn record(&self, record: Arc<crate::reply_record::Record>) {
        let _ = self.record.set(record);
    }

    /// The reply's record, once the app records it.
    pub fn recorded(&self) -> Option<Arc<crate::reply_record::Record>> {
        self.record.get().cloned()
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn conversation(&self) -> Option<&str> {
        self.conversation.as_deref()
    }

    /// Does `join` as the reply takes over the process of one that waited for background work.
    pub fn joining(&self, join: impl FnOnce() + Send + 'static) {
        *lock(&self.joins) = Some(Box::new(join));
    }

    /// Sends an event to each window following the reply, keeping it for a window that reloads,
    /// once the reply's record took it and the device that asked for the reply heard it. A window
    /// that no longer takes events is let go: the reply runs on whatever happens to it, and the
    /// window, whose channel then waits for the event it missed, follows it again once it finds the
    /// reply ahead of it.
    pub fn send(&self, event: RunEvent) -> Result<(), String> {
        if let Some(record) = self.record.get() {
            if record.leaves_out(&event) {
                return Ok(());
            }
            record.event(&event);
        }
        if matches!(event, RunEvent::TakeOver) {
            let join = lock(&self.joins).take();
            if let Some(join) = join {
                join();
            }
        }
        if let Some(heard) = &self.heard {
            heard(&event);
        }
        let mut state = lock(&self.state);
        state.seq += 1;
        let seq = state.seq;
        state.followers.retain(|(_, window)| {
            let delivery = Delivery {
                events: vec![event.clone()],
                seq,
            };
            window(delivery).is_ok()
        });
        state.keep(seq, event);
        Ok(())
    }

    /// Follows the reply from `window` for the interface `follower`: sends what it reported after
    /// the number `after`, or all of it, forwards the rest, and answers with its end. A later
    /// follower of the same interface takes its place; another interface's follows on beside it. A
    /// window that missed part of what was sent again is not fed, since its channel waits for that
    /// part: it follows again from what it holds.
    pub async fn follow(&self, follower: Follower, window: Window, after: Option<u64>) -> End {
        {
            let mut state = lock(&self.state);
            state
                .followers
                .retain(|(following, _)| *following != follower);
            if state.replay(&window, after) {
                state.followers.push((follower, window));
            }
        }
        let mut end = self.end.subscribe();
        let answer = end
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|end| end.clone());
        answer.unwrap_or_else(|| Err("This response stopped without an answer.".into()))
    }

    #[cfg(test)]
    fn kept(&self) -> Vec<RunEvent> {
        lock(&self.state)
            .events
            .iter()
            .map(|(_, event)| event.clone())
            .collect()
    }
}

impl State {
    fn keep(&mut self, seq: u64, event: RunEvent) {
        match place(&event) {
            Place::Kept(key) => match self.places.get(&key) {
                Some(&index) => self.events[index] = (seq, event),
                None => {
                    self.places.insert(key, self.events.len());
                    self.events.push((seq, event));
                }
            },
            Place::Added => self.events.push((seq, event)),
            Place::Dropped => {}
        }
    }

    /// Sends `window` each kept event whose latest report came after the number `after`, in
    /// their places and in batches, the last saying the number of the newest event; with nothing
    /// newer, only that number. A number this reply never reached, or none, sends everything.
    /// False once a send failed.
    fn replay(&self, window: &Window, after: Option<u64>) -> bool {
        let after = after.filter(|after| *after <= self.seq).unwrap_or(0);
        let newer: Vec<&RunEvent> = self
            .events
            .iter()
            .filter(|(seq, _)| *seq > after)
            .map(|(_, event)| event)
            .collect();
        if newer.is_empty() {
            let delivery = Delivery {
                events: Vec::new(),
                seq: self.seq,
            };
            return window(delivery).is_ok();
        }
        let batches = newer.chunks(REPLAY_BATCH);
        let last = batches.len() - 1;
        for (index, batch) in batches.enumerate() {
            let delivery = Delivery {
                events: batch.iter().map(|event| (*event).clone()).collect(),
                // Only the whole replay brings the window up to the reply's newest event.
                seq: if index == last { self.seq } else { after },
            };
            if window(delivery).is_err() {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// The interface the tests follow replies from, as the desktop window does.
    const WINDOW: Follower = 1;

    /// What a window received: its events, and each message's size and number.
    type Received = (Arc<Mutex<Vec<RunEvent>>>, Arc<Mutex<Vec<(usize, u64)>>>);

    fn recorder() -> (Window, Arc<Mutex<Vec<RunEvent>>>) {
        let (window, (seen, _)) = numbered();
        (window, seen)
    }

    fn numbered() -> (Window, Received) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let messages = Arc::new(Mutex::new(Vec::new()));
        let (into, sizes) = (seen.clone(), messages.clone());
        let window: Window = Arc::new(move |delivery: Delivery| {
            lock(&sizes).push((delivery.events.len(), delivery.seq));
            lock(&into).extend(delivery.events);
            Ok(())
        });
        (window, (seen, messages))
    }

    fn text(value: &str) -> RunEvent {
        RunEvent::Text { text: value.into() }
    }

    fn progress(id: &str, revision: u64, text: &str) -> RunEvent {
        RunEvent::Progress {
            id: id.into(),
            revision,
            text: text.into(),
        }
    }

    fn texts(events: &[RunEvent]) -> Vec<String> {
        events
            .iter()
            .map(|event| match event {
                RunEvent::Text { text } => format!("text {text}"),
                RunEvent::Progress { id, text, .. } => format!("{id} {text}"),
                RunEvent::Activity { text } => format!("activity {text}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn keeps_each_thing_where_it_was_first_reported_at_its_latest_report() {
        let feeds = Feeds::default();
        let (window, _) = recorder();
        let feed = feeds.open("run", Some("chat".into()), false, WINDOW, window);
        for event in [
            text("He"),
            progress("p1", 0, "Reading"),
            text("Hello"),
            progress("p2", 0, "Writing"),
            progress("p1", 1, "Read the files"),
            RunEvent::Activity {
                text: "Starting".into(),
            },
            RunEvent::Activity {
                text: "Starting".into(),
            },
            RunEvent::SkillsChanged,
            text(""),
        ] {
            feed.send(event).unwrap();
        }
        assert_eq!(
            texts(&feed.kept()),
            [
                "text ",
                "p1 Read the files",
                "p2 Writing",
                "activity Starting"
            ]
        );
    }

    #[tokio::test]
    async fn a_reloaded_window_follows_the_reply_from_its_start() {
        let feeds = Arc::new(Feeds::default());
        let (first, seen_first) = recorder();
        let feed = feeds.open("run", Some("chat".into()), true, WINDOW, first);
        feed.send(progress("p1", 0, "Reading")).unwrap();
        feeds.detach(WINDOW);
        // Nothing reaches the document that reloaded, and the reply runs on.
        feed.send(text("Answer")).unwrap();
        assert_eq!(lock(&seen_first).len(), 1);
        assert_eq!(
            feeds.live(),
            [LiveRun {
                run_id: "run".into(),
                conversation_id: Some("chat".into()),
                job: true,
                ended: false,
                peer: None,
                report: None,
                seq: 2,
            }]
        );
        let (second, seen_second) = recorder();
        let follower = {
            let feed = feed.clone();
            tokio::spawn(async move { feed.follow(WINDOW, second, None).await })
        };
        tokio::task::yield_now().await;
        while lock(&seen_second).len() < 2 {
            tokio::task::yield_now().await;
        }
        feed.send(text("Answer, whole")).unwrap();
        feeds.finish(&feed, Ok("complete".into()));
        assert_eq!(follower.await.unwrap(), Ok("complete".into()));
        assert_eq!(
            texts(&lock(&seen_second)),
            ["p1 Reading", "text Answer", "text Answer, whole"]
        );
    }

    #[tokio::test]
    async fn two_interfaces_follow_one_reply_and_a_reload_of_one_leaves_the_other() {
        const OTHER: Follower = 2;
        let feeds = Arc::new(Feeds::default());
        let (window, seen_by_window) = recorder();
        let feed = feeds.open("run", Some("chat".into()), false, WINDOW, window);
        feed.send(text("He")).unwrap();
        // The other interface takes the reply up from its start, and each hears what comes.
        let (other, seen_by_other) = recorder();
        let following = {
            let (feed, other) = (feed.clone(), other.clone());
            tokio::spawn(async move { feed.follow(OTHER, other, None).await })
        };
        while lock(&feed.state).followers.len() < 2 {
            tokio::task::yield_now().await;
        }
        feed.send(text("Hello")).unwrap();
        assert_eq!(texts(&lock(&seen_by_window)), ["text He", "text Hello"]);
        assert_eq!(texts(&lock(&seen_by_other)), ["text He", "text Hello"]);
        // The window reloads: the other follows on, and the window's new document takes it up.
        feeds.detach(WINDOW);
        feed.send(text("Hello!")).unwrap();
        assert_eq!(lock(&seen_by_window).len(), 2);
        assert_eq!(texts(&lock(&seen_by_other)).last().unwrap(), "text Hello!");
        let (reloaded, seen_after_reload) = recorder();
        let refollowed = {
            let (feed, reloaded) = (feed.clone(), reloaded.clone());
            tokio::spawn(async move { feed.follow(WINDOW, reloaded, Some(1)).await })
        };
        while lock(&feed.state).followers.len() < 2 {
            tokio::task::yield_now().await;
        }
        assert_eq!(texts(&lock(&seen_after_reload)), ["text Hello!"]);
        feeds.finish(&feed, Ok("complete".into()));
        assert_eq!(following.await.unwrap(), Ok("complete".into()));
        assert_eq!(refollowed.await.unwrap(), Ok("complete".into()));
        // The first that has the end lets the reply go; the other has it all the same.
        feeds.release(&feed, OTHER, &other);
        assert!(feeds.live().is_empty());
        feeds.release(&feed, WINDOW, &reloaded);
    }

    #[tokio::test]
    async fn a_reply_that_ended_unfollowed_waits_for_a_window() {
        let feeds = Arc::new(Feeds::default());
        let (window, _) = recorder();
        let feed = feeds.open("run", None, false, WINDOW, window);
        feed.send(text("Done")).unwrap();
        feeds.detach(WINDOW);
        feeds.finish(&feed, Err("The provider failed".into()));
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(feeds.live()[0].ended);
        let (later, seen) = recorder();
        let feed = feeds.get("run").unwrap();
        assert_eq!(
            feed.follow(WINDOW, later.clone(), None).await,
            Err("The provider failed".into())
        );
        assert_eq!(texts(&lock(&seen)), ["text Done"]);
        feeds.release(&feed, WINDOW, &later);
        assert!(feeds.live().is_empty());
    }

    #[tokio::test]
    async fn a_follower_that_reloaded_leaves_the_reply_to_the_next_one() {
        let feeds = Arc::new(Feeds::default());
        let (window, _) = recorder();
        let feed = feeds.open("run", None, false, WINDOW, window);
        feeds.detach(WINDOW);
        let (first, _) = recorder();
        let following = {
            let (feed, first) = (feed.clone(), first.clone());
            tokio::spawn(async move { feed.follow(WINDOW, first, None).await })
        };
        tokio::task::yield_now().await;
        while lock(&feed.state).followers.is_empty() {
            tokio::task::yield_now().await;
        }
        feeds.detach(WINDOW);
        feeds.finish(&feed, Ok("complete".into()));
        assert_eq!(following.await.unwrap(), Ok("complete".into()));
        feeds.release(&feed, WINDOW, &first);
        assert!(feeds.live()[0].ended, "the next window still takes the end");
        let (second, seen) = recorder();
        feed.send(text("late")).unwrap();
        assert_eq!(
            feed.follow(WINDOW, second.clone(), None).await,
            Ok("complete".into())
        );
        assert_eq!(texts(&lock(&seen)), ["text late"]);
        feeds.release(&feed, WINDOW, &second);
        assert!(feeds.live().is_empty());
    }

    #[tokio::test]
    async fn a_reply_that_took_over_a_turn_of_its_own_waits_for_its_window_with_the_message() {
        let feeds = Arc::new(Feeds::default());
        let peer = crate::peer_replies::PeerTurn {
            chat_id: Some("sender".into()),
            name: "Fix inventory UI".into(),
            text: "Your build is done.".into(),
            at: 1,
            ids: crate::peer_replies::TurnIds::default(),
        };
        let feed = feeds.open_unfollowed(
            "run",
            "chat".into(),
            crate::peer_replies::Begun::Peer(peer.clone()),
        );
        feed.send(text("Thanks")).unwrap();
        assert!(feeds.live().is_empty(), "its chat has yet to take it in");
        feeds.list(&feed);
        let live = feeds.live();
        assert_eq!(live[0].conversation_id.as_deref(), Some("chat"));
        assert_eq!(live[0].peer.as_ref(), Some(&peer));
        assert!(live[0].report.is_none());
        assert!(!live[0].job && !live[0].ended);
        let listed = serde_json::to_value(&live[0]).unwrap();
        assert_eq!(listed["peer"]["chatId"], "sender");
        assert_eq!(listed["peer"]["text"], "Your build is done.");
        assert!(listed.get("report").is_none());
        // Its end waits for the window that follows it, which hears what it reported.
        feeds.finish(&feed, Ok("complete".into()));
        let (window, seen) = recorder();
        assert_eq!(
            feed.follow(WINDOW, window.clone(), None).await,
            Ok("complete".into())
        );
        assert_eq!(texts(&lock(&seen)), ["text Thanks"]);
        feeds.release(&feed, WINDOW, &window);
        assert!(feeds.live().is_empty());
        // One begun for a report lists it in the message's place.
        let report = crate::peer_replies::ReportTurn {
            kind: "monitor",
            text: "Monitor event: \"PR reviews\"".into(),
            at: 2,
            ids: crate::peer_replies::TurnIds::default(),
        };
        let feed = feeds.open_unfollowed(
            "reported",
            "chat".into(),
            crate::peer_replies::Begun::Report(report.clone()),
        );
        feeds.list(&feed);
        let listed = serde_json::to_value(&feeds.live()[0]).unwrap();
        assert_eq!(
            listed["report"],
            serde_json::json!({"kind":"monitor","text":"Monitor event: \"PR reviews\"","at":2})
        );
        assert!(listed.get("peer").is_none());
        // Replies a window asked for list no message.
        let feeds = Arc::new(Feeds::default());
        let (window, _) = recorder();
        feeds.open("asked", None, false, WINDOW, window);
        let listed = serde_json::to_value(&feeds.live()[0]).unwrap();
        assert!(listed.get("peer").is_none() && listed.get("report").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn the_device_that_asked_hears_every_event_with_or_without_a_window() {
        let feeds = Arc::new(Feeds::default());
        let told = Arc::new(Mutex::new(Vec::new()));
        let into = told.clone();
        let heard: Heard = Arc::new(move |event| lock(&into).push(event.clone()));
        let feed = feeds.open_heard("run", Some("chat".into()), heard);
        assert!(feeds.live()[0].job);
        feed.send(text("He")).unwrap();
        let (window, seen) = recorder();
        let following = {
            let feed = feed.clone();
            tokio::spawn(async move { feed.follow(WINDOW, window, None).await })
        };
        while lock(&feed.state).followers.is_empty() {
            tokio::task::yield_now().await;
        }
        feed.send(text("Hello")).unwrap();
        feeds.detach(WINDOW);
        // What a window never replays reaches the device too.
        feed.send(RunEvent::SkillsChanged).unwrap();
        assert_eq!(
            texts(&lock(&told)),
            ["text He", "text Hello", "SkillsChanged"]
        );
        assert_eq!(texts(&lock(&seen)), ["text He", "text Hello"]);
        feeds.finish(&feed, Ok("complete".into()));
        assert_eq!(following.await.unwrap(), Ok("complete".into()));
        // Its chat may hold it nowhere here, and it goes all the same.
        tokio::time::sleep(KEPT_AFTER_END * 2).await;
        assert!(feeds.live().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_end_its_window_received_is_kept_only_a_while() {
        let feeds = Arc::new(Feeds::default());
        let (window, _) = recorder();
        let feed = feeds.open("run", None, false, WINDOW, window);
        feeds.finish(&feed, Ok("complete".into()));
        tokio::time::sleep(KEPT_AFTER_END / 2).await;
        assert_eq!(feeds.live().len(), 1, "a reload may still take it");
        tokio::time::sleep(KEPT_AFTER_END).await;
        assert!(feeds.live().is_empty());
    }

    #[test]
    fn a_window_that_fails_is_let_go_and_the_reply_runs_on() {
        let feeds = Feeds::default();
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let window: Window = Arc::new(move |_| {
            flag.store(true, Ordering::SeqCst);
            Err("closed".into())
        });
        let feed = feeds.open("run", None, false, WINDOW, window);
        assert!(feed.send(text("a")).is_ok());
        assert!(failed.load(Ordering::SeqCst));
        assert!(lock(&feed.state).followers.is_empty());
        assert!(feed.send(text("ab")).is_ok());
        assert_eq!(texts(&feed.kept()), ["text ab"]);
    }

    #[test]
    fn each_event_takes_the_next_number_and_a_window_follows_again_from_what_it_holds() {
        let feeds = Feeds::default();
        let (window, (_, live)) = numbered();
        let feed = feeds.open("run", None, false, WINDOW, window);
        for event in [
            progress("p1", 0, "Reading"),
            text("Hello"),
            progress("p2", 0, "Writing"),
            progress("p1", 1, "Read the files"),
            RunEvent::SkillsChanged,
        ] {
            feed.send(event).unwrap();
        }
        // Every event takes a number, those never kept included.
        assert_eq!(*lock(&live), [(1, 1), (1, 2), (1, 3), (1, 4), (1, 5)]);
        assert_eq!(feeds.live()[0].seq, 5);
        let state = lock(&feed.state);
        // A window that holds everything up to 2 receives what changed since, in its places.
        let (again, (seen, messages)) = numbered();
        assert!(state.replay(&again, Some(2)));
        assert_eq!(texts(&lock(&seen)), ["p1 Read the files", "p2 Writing"]);
        assert_eq!(*lock(&messages), [(2, 5)]);
        // One that holds everything hears only how far the reply is.
        let (current, (seen, messages)) = numbered();
        assert!(state.replay(&current, Some(5)));
        assert!(lock(&seen).is_empty());
        assert_eq!(*lock(&messages), [(0, 5)]);
        // A number this reply never reached takes everything again, as a reloaded window does.
        for after in [None, Some(99)] {
            let (whole, (seen, messages)) = numbered();
            assert!(state.replay(&whole, after));
            assert_eq!(
                texts(&lock(&seen)),
                ["p1 Read the files", "text Hello", "p2 Writing"]
            );
            assert_eq!(*lock(&messages), [(3, 5)]);
        }
    }

    #[test]
    fn a_long_reply_is_sent_again_in_few_messages() {
        // 2026-12-19: a reply of 14,708 kept events replayed one per message ran past the 10,000
        // messages Windows keeps posted for the window thread, and its window waited for the one
        // that failed from then on.
        let feeds = Feeds::default();
        let (window, _) = recorder();
        let feed = feeds.open("run", None, false, WINDOW, window);
        for index in 0..15_000 {
            feed.send(progress(&format!("p{index}"), 0, "Working"))
                .unwrap();
        }
        let (again, (seen, messages)) = numbered();
        assert!(lock(&feed.state).replay(&again, None));
        assert_eq!(lock(&seen).len(), 15_000);
        let messages = lock(&messages);
        assert_eq!(messages.len(), 15_000usize.div_ceil(REPLAY_BATCH));
        assert!(messages.len() < 100);
        // The window holds the newest event only once the last message has come.
        let (last, firsts) = messages.split_last().unwrap();
        assert!(firsts
            .iter()
            .all(|&(size, seq)| size == REPLAY_BATCH && seq == 0));
        assert_eq!(last.1, 15_000);
    }

    #[tokio::test]
    async fn a_window_that_missed_part_of_the_replay_is_not_fed_and_follows_again() {
        let feeds = Arc::new(Feeds::default());
        let (window, _) = recorder();
        let feed = feeds.open("run", None, false, WINDOW, window);
        for index in 0..(REPLAY_BATCH + 10) {
            feed.send(progress(&format!("p{index}"), 0, "Working"))
                .unwrap();
        }
        feeds.detach(WINDOW);
        // The second message of the replay never reaches the window.
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let broken: Window = Arc::new(move |_| match counted.fetch_add(1, Ordering::SeqCst) {
            1 => Err("The window thread's queue is full".into()),
            _ => Ok(()),
        });
        let following = {
            let (feed, broken) = (feed.clone(), broken.clone());
            tokio::spawn(async move { feed.follow(WINDOW, broken, None).await })
        };
        while calls.load(Ordering::SeqCst) < 2 {
            tokio::task::yield_now().await;
        }
        tokio::task::yield_now().await;
        assert!(lock(&feed.state).followers.is_empty());
        // What the reply reports later goes to no window whose channel waits for a lost message.
        feed.send(text("Later")).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        // Following again from what it holds sends the rest and feeds the window from then on.
        let (again, (seen, messages)) = numbered();
        let refollowed = {
            let (feed, again) = (feed.clone(), again.clone());
            tokio::spawn(async move { feed.follow(WINDOW, again, Some(0)).await })
        };
        while lock(&feed.state).followers.is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(lock(&seen).len(), REPLAY_BATCH + 11);
        assert_eq!(
            lock(&messages).last(),
            Some(&(11, REPLAY_BATCH as u64 + 11))
        );
        feed.send(text("Done")).unwrap();
        assert_eq!(lock(&messages).last(), Some(&(1, REPLAY_BATCH as u64 + 12)));
        feeds.finish(&feed, Ok("complete".into()));
        // Both calls answer with the reply's end.
        assert_eq!(following.await.unwrap(), Ok("complete".into()));
        assert_eq!(refollowed.await.unwrap(), Ok("complete".into()));
        feeds.release(&feed, WINDOW, &again);
        assert!(feeds.live().is_empty());
    }
}
